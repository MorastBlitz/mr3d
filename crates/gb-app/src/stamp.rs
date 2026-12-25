//! Embossing text, shapes and pictures onto a body, and reliefs from pictures.

use std::path::Path;

use eframe::egui;
use gb_core::{DVec2, DVec3, EntityId, Mesh};
use gb_doc::Body;
use gb_io::font::{Font, system_fonts, text_contours};
use gb_io::picture::{Picture, read_picture};
use gb_kernel::{Emboss, Face, Projection, Shape, Snapped};
use gb_view::Camera;

use super::edit::length_field;
use super::{SolidBuilder, gizmo, style};

/// Pictures are reduced to this many pixels along the longer side.
const PICTURE_PIXELS: u32 = 256;
/// How close, on screen, the pattern has to come to a middle line to catch.
const SNAP_PIXELS: f64 = 12.0;
/// Side of a shape in the picker, in points.
const SWATCH: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Text,
    Shape(Shape),
    Picture,
}

/// The open emboss tool.
pub(super) struct Stamp {
    target: EntityId,
    source: Source,
    text: String,
    font: usize,
    picture: Option<(String, Picture)>,
    bright: bool,
    how: Emboss,
    /// Outlines of the current source; `None` until built.
    contours: Option<(Contours, Vec<Vec<DVec2>>)>,
    /// The preview lines and what they were computed for.
    preview: Option<(Emboss, Vec<Vec<DVec3>>)>,
    /// While dragging: where the middle sits relative to the pointer.
    drag: Option<egui::Vec2>,
    /// The face the pattern last snapped on, for the guide lines.
    snapped: Option<(Face, Snapped)>,
}

/// What the cached outlines were built from.
#[derive(PartialEq)]
struct Contours {
    source: Source,
    text: String,
    font: usize,
    bright: bool,
    picture: String,
}

/// Millimetres that look like `SNAP_PIXELS` at this spot.
fn reach(camera: &Camera, rect: egui::Rect, at: DVec3, along: DVec3) -> Option<f64> {
    let from = gizmo::screen_point(camera, rect, at)?;
    let to = gizmo::screen_point(camera, rect, at + along)?;
    let pixels = f64::from(from.distance(to));
    (pixels > 0.1).then(|| SNAP_PIXELS / pixels)
}

/// A picture waiting to become a plate.
pub(super) struct Relief {
    name: String,
    picture: Picture,
    width: f64,
    base: f64,
    height: f64,
    dark_high: bool,
}

fn file_name(path: &Path) -> String {
    path.file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Bild".to_owned())
}

/// Asks for a picture file and reads it.
fn pick_picture() -> Option<Result<(String, Picture), String>> {
    let path = rfd::FileDialog::new()
        .add_filter("Bilder", &["png", "jpg", "jpeg", "bmp"])
        .pick_file()?;
    Some(
        std::fs::read(&path)
            .map_err(|error| format!("Datei nicht lesbar: {error}"))
            .and_then(|bytes| {
                read_picture(&bytes, PICTURE_PIXELS)
                    .map_err(|error| format!("Bild nicht lesbar: {error}"))
            })
            .map(|picture| (file_name(&path), picture)),
    )
}

fn default_font(fonts: &[Font]) -> usize {
    ["Segoe UI", "Arial", "Helvetica"]
        .iter()
        .find_map(|wanted| fonts.iter().position(|font| font.name == *wanted))
        .unwrap_or(0)
}

/// A small drawing of a shape that can be chosen.
fn swatch(ui: &mut egui::Ui, shape: Shape, chosen: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(SWATCH), egui::Sense::click());
    let visuals = ui.visuals();
    if chosen {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(5), visuals.selection.bg_fill);
    } else if response.hovered() {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(5),
            visuals.widgets.inactive.bg_fill,
        );
    }
    // Wide shapes such as the arrow still have to fit.
    let scale = f64::from(SWATCH) * 0.62;
    for contour in shape.contours() {
        let points = contour
            .iter()
            .map(|point| rect.center() + egui::vec2(point.x as f32, -point.y as f32) * scale as f32)
            .collect();
        ui.painter().add(egui::Shape::closed_line(
            points,
            egui::Stroke::new(1.5, visuals.text_color()),
        ));
    }
    response.clicked()
}

impl SolidBuilder {
    /// Opens the emboss tool for the first selected body.
    pub(super) fn open_stamp(&mut self) {
        let Some(body) = self
            .document
            .selection()
            .first()
            .and_then(|id| self.document.get(*id))
        else {
            return;
        };
        let target = body.id;
        // Start in the middle of the side facing the viewer.
        let mesh = body.world_mesh();
        let bounds = mesh.bounds();
        let centre = bounds.center();
        let toward = self.camera.eye().as_dvec3() - centre;
        let side = if toward.x.abs() > toward.y.abs() {
            DVec3::X * toward.x.signum()
        } else {
            DVec3::Y * toward.y.signum()
        };
        let outside = centre + side * bounds.size().length();
        let (anchor, normal) =
            gb_kernel::raycast(&mesh, outside, -side).unwrap_or((bounds.max, DVec3::Z));
        let size = (mesh.bounds().size().length() * 0.15).round().max(3.0);

        let fonts = self.fonts.get_or_insert_with(system_fonts);
        self.stamp = Some(Stamp {
            target,
            source: Source::Text,
            text: "Text".to_owned(),
            font: default_font(fonts),
            picture: None,
            bright: false,
            how: Emboss {
                projection: Projection::Planar,
                anchor,
                normal,
                size,
                angle: 0.0,
                depth: 1.0,
                raised: true,
                bevel: false,
            },
            contours: None,
            preview: None,
            drag: None,
            snapped: None,
        });
        self.tool = None;
        self.measure = None;
        self.status = "Prägen: Muster mit der Maus auf dem Objekt verschieben".to_owned();
    }

    /// Puts the pattern under the pointer: a click moves it there, and a
    /// drag that starts on the body carries it along. Returns whether such a
    /// drag is under way, so that it does not turn the view as well.
    pub(super) fn stamp_interaction(
        &mut self,
        rect: egui::Rect,
        response: &egui::Response,
        free: bool,
    ) -> bool {
        let Some(stamp) = &mut self.stamp else {
            return false;
        };
        let Some(mesh) = self
            .document
            .get(stamp.target)
            .map(|body| body.world_mesh())
        else {
            return false;
        };
        let primary = egui::PointerButton::Primary;
        let hit = |pointer: egui::Pos2| {
            let (origin, direction) = gizmo::ray(&self.camera, rect, pointer)?;
            gb_kernel::raycast(&mesh, origin, direction)
        };

        if response.drag_started_by(primary)
            && let Some(start) = response.ctx.input(|input| input.pointer.press_origin())
            && hit(start).is_some()
        {
            // Grabbed inside the pattern, it keeps its place under the
            // pointer; grabbed elsewhere, its middle jumps to the pointer.
            let outline = stamp.preview.as_ref().map(|(_, lines)| {
                egui::Rect::from_points(
                    &lines
                        .iter()
                        .flatten()
                        .filter_map(|point| gizmo::screen_point(&self.camera, rect, *point))
                        .collect::<Vec<_>>(),
                )
            });
            let offset = gizmo::screen_point(&self.camera, rect, stamp.how.anchor)
                .filter(|_| outline.is_some_and(|area| area.contains(start)))
                .map_or(egui::Vec2::ZERO, |middle| middle - start);
            stamp.drag = Some(offset);
        }
        if response.drag_stopped() {
            stamp.drag = None;
            stamp.snapped = None;
        }

        let offset = if response.dragged_by(primary) {
            stamp.drag
        } else {
            response.clicked().then_some(egui::Vec2::ZERO)
        };
        if let Some(offset) = offset
            && let Some(pointer) = response.interact_pointer_pos()
            && let Some((point, normal)) = hit(pointer + offset)
        {
            stamp.how.normal = normal;
            stamp.how.anchor = point;
            stamp.snapped = None;
            if free
                && let Some(face) = gb_kernel::flat_face(&mesh, point, normal)
                && let Some(reach) = reach(&self.camera, rect, point, face.right)
            {
                let snapped = face.snap(point, reach);
                stamp.how.anchor = snapped.point;
                stamp.snapped = Some((face, snapped));
            }
        }
        stamp.drag.is_some()
    }

    /// Builds the outlines of the chosen source when something changed.
    fn refresh_contours(&mut self) {
        let Some(stamp) = &mut self.stamp else {
            return;
        };
        let key = Contours {
            source: stamp.source,
            text: stamp.text.clone(),
            font: stamp.font,
            bright: stamp.bright,
            picture: stamp
                .picture
                .as_ref()
                .map_or_else(String::new, |(name, _)| name.clone()),
        };
        if stamp.contours.as_ref().is_some_and(|(old, _)| *old == key) {
            return;
        }
        let mut contours = match stamp.source {
            Source::Shape(shape) => shape.contours(),
            Source::Picture => stamp
                .picture
                .as_ref()
                .map_or_else(Vec::new, |(_, picture)| {
                    let mask: Vec<bool> = picture
                        .values
                        .iter()
                        .map(|value| (*value > 0.5) == stamp.bright)
                        .collect();
                    gb_kernel::trace(&mask, picture.columns)
                }),
            Source::Text => self
                .fonts
                .as_ref()
                .and_then(|fonts| fonts.get(stamp.font))
                .and_then(|font| {
                    let data = std::fs::read(&font.path).ok()?;
                    text_contours(&data, font.index, &stamp.text).ok()
                })
                .unwrap_or_default(),
        };
        gb_kernel::shapes::normalise(&mut contours);
        stamp.contours = Some((key, contours));
        stamp.preview = None;
    }

    /// Draws the outlines where they would be embossed.
    pub(super) fn paint_stamp(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        self.refresh_contours();
        let Some(stamp) = &mut self.stamp else {
            return;
        };
        let Some((_, contours)) = &stamp.contours else {
            return;
        };
        if stamp
            .preview
            .as_ref()
            .is_none_or(|(how, _)| *how != stamp.how)
        {
            let Some(mesh) = self
                .document
                .get(stamp.target)
                .map(|body| body.world_mesh())
            else {
                return;
            };
            let lines = gb_kernel::emboss_outline(&mesh, contours, &stamp.how);
            stamp.preview = Some((stamp.how, lines));
        }
        let Some((_, lines)) = &stamp.preview else {
            return;
        };
        let painter = ui.painter().with_clip_rect(rect);
        if let Some((face, snapped)) = &stamp.snapped {
            for (on, direction, half) in [
                (snapped.upright, face.up, face.half.y),
                (snapped.level, face.right, face.half.x),
            ] {
                let ends = [-half, half].map(|step| {
                    gizmo::screen_point(&self.camera, rect, face.middle + direction * step)
                });
                if on && let [Some(from), Some(to)] = ends {
                    painter.add(egui::Shape::dashed_line(
                        &[from, to],
                        egui::Stroke::new(1.0, style::ACCENT),
                        6.0,
                        4.0,
                    ));
                }
            }
        }
        for line in lines {
            let points: Option<Vec<egui::Pos2>> = line
                .iter()
                .map(|point| gizmo::screen_point(&self.camera, rect, *point))
                .collect();
            if let Some(points) = points {
                painter.add(egui::Shape::closed_line(
                    points,
                    egui::Stroke::new(1.5, style::ACCENT),
                ));
            }
        }
    }

    fn apply_stamp(&mut self, context: &egui::Context) {
        self.refresh_contours();
        let Some(stamp) = &self.stamp else {
            return;
        };
        let Some(mesh) = self
            .document
            .get(stamp.target)
            .map(|body| body.world_mesh())
        else {
            return;
        };
        let contours = stamp
            .contours
            .as_ref()
            .map_or_else(Vec::new, |(_, contours)| contours.clone());
        if contours.is_empty() {
            self.status = "Prägen: Es gibt noch nichts zu prägen".to_owned();
            return;
        }
        let (target, how) = (stamp.target, stamp.how);
        self.start(context, "Prägen", move |progress| {
            let result: Mesh = gb_kernel::emboss(&mesh, &contours, &how, progress)
                .map_err(|error| super::edit::explain("Prägen", error))?;
            Ok(vec![(target, vec![result])])
        });
    }

    fn stamp_window(&mut self, context: &egui::Context) {
        let Some(stamp) = &mut self.stamp else {
            return;
        };
        if self.document.get(stamp.target).is_none() {
            self.stamp = None;
            return;
        }
        let unit = self.unit;
        let fonts = self.fonts.as_deref().unwrap_or_default();
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let mut load = false;
        egui::Window::new("Prägen")
            .id(egui::Id::unique("stamp"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(14.0, 140.0))
            .show(context, |ui| {
                ui.set_max_width(260.0);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut stamp.source, Source::Text, "Text");
                    let shape = matches!(stamp.source, Source::Shape(_));
                    if ui.selectable_label(shape, "Form").clicked() && !shape {
                        stamp.source = Source::Shape(Shape::Star);
                    }
                    ui.selectable_value(&mut stamp.source, Source::Picture, "Bild");
                });
                ui.separator();
                match stamp.source {
                    Source::Text => {
                        ui.add(egui::TextEdit::singleline(&mut stamp.text).desired_width(250.0));
                        let chosen = fonts.get(stamp.font).map_or("", |font| font.name.as_str());
                        egui::ComboBox::from_id_salt("font")
                            .width(250.0)
                            .selected_text(chosen)
                            .show_ui(ui, |ui| {
                                for (index, font) in fonts.iter().enumerate() {
                                    ui.selectable_value(&mut stamp.font, index, &font.name);
                                }
                            });
                    }
                    Source::Shape(chosen) => {
                        ui.horizontal_wrapped(|ui| {
                            for shape in Shape::ALL {
                                if swatch(ui, shape, shape == chosen) {
                                    stamp.source = Source::Shape(shape);
                                }
                            }
                        });
                    }
                    Source::Picture => {
                        load = ui.button("Bild wählen …").clicked();
                        match &stamp.picture {
                            Some((name, _)) => ui.label(name),
                            None => ui.weak("Am besten schwarz auf weiß"),
                        };
                        ui.checkbox(&mut stamp.bright, "helle Stellen prägen");
                    }
                }
                ui.separator();
                let how = &mut stamp.how;
                egui::Grid::new("stamp-values")
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label("Projektion");
                        ui.horizontal(|ui| {
                            for (projection, label) in [
                                (Projection::Planar, "Flach"),
                                (Projection::Cylindrical, "Zylinder"),
                                (Projection::Spherical, "Kugel"),
                            ] {
                                ui.selectable_value(&mut how.projection, projection, label);
                            }
                        });
                        ui.end_row();
                        ui.label("Höhe");
                        length_field(ui, &mut how.size, unit);
                        how.size = how.size.max(0.5);
                        ui.end_row();
                        ui.label("Drehung");
                        ui.add(egui::DragValue::new(&mut how.angle).suffix("°"));
                        ui.end_row();
                        ui.label("Richtung");
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut how.raised, true, "Erhaben");
                            ui.selectable_value(&mut how.raised, false, "Vertieft");
                        });
                        ui.end_row();
                        ui.label("Tiefe");
                        length_field(ui, &mut how.depth, unit);
                        how.depth = how.depth.max(0.1);
                        ui.end_row();
                        ui.label("Kanten");
                        ui.checkbox(&mut how.bevel, "abschrägen");
                        ui.end_row();
                    });
                ui.weak("Mit der Maus verschieben. Alt hält das Einrasten aus.");
                ui.separator();
                ui.horizontal(|ui| {
                    apply = ui.button("Prägen").clicked();
                    cancel = ui.button("Abbrechen").clicked();
                });
            });

        if load {
            match pick_picture() {
                Some(Ok(picture)) => stamp.picture = Some(picture),
                Some(Err(message)) => self.status = message,
                None => {}
            }
        }
        if !open || cancel {
            self.stamp = None;
        } else if apply {
            self.apply_stamp(context);
        }
    }

    pub(super) fn open_relief(&mut self) {
        match pick_picture() {
            Some(Ok((name, picture))) => {
                self.relief = Some(Relief {
                    name,
                    picture,
                    width: 80.0,
                    base: 1.0,
                    height: 3.0,
                    dark_high: true,
                });
            }
            Some(Err(message)) => self.status = message,
            None => {}
        }
    }

    fn build_relief(&mut self) {
        let Some(relief) = &self.relief else {
            return;
        };
        let heights: Vec<f64> = relief
            .picture
            .values
            .iter()
            .map(|value| {
                if relief.dark_high {
                    1.0 - value
                } else {
                    *value
                }
            })
            .collect();
        let built = gb_kernel::relief(
            &heights,
            relief.picture.columns,
            relief.width,
            relief.base,
            relief.height,
        );
        match built {
            Ok(mesh) => {
                let name = relief.name.clone();
                self.document.edit("Relief", |document| {
                    let id = document.add(Body::new(name, mesh));
                    document.select_only(id);
                });
                self.relief = None;
                self.meshes_dirty = true;
                self.instances_dirty = true;
                self.camera.frame(&self.document.bounds());
                self.status = "Relief erzeugt".to_owned();
            }
            Err(_) => self.status = "Relief: Das Bild ist dafür zu klein".to_owned(),
        }
    }

    fn relief_window(&mut self, context: &egui::Context) {
        let Some(relief) = &mut self.relief else {
            return;
        };
        let unit = self.unit;
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new("Relief aus Bild")
            .id(egui::Id::unique("relief"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(14.0, 140.0))
            .show(context, |ui| {
                ui.label(&relief.name);
                egui::Grid::new("relief-values")
                    .num_columns(2)
                    .show(ui, |ui| {
                        for (label, value) in [
                            ("Breite", &mut relief.width),
                            ("Grundplatte", &mut relief.base),
                            ("Reliefhöhe", &mut relief.height),
                        ] {
                            ui.label(label);
                            length_field(ui, value, unit);
                            *value = value.max(0.2);
                            ui.end_row();
                        }
                    });
                ui.checkbox(&mut relief.dark_high, "dunkle Stellen stehen höher");
                ui.separator();
                ui.horizontal(|ui| {
                    apply = ui.button("Erzeugen").clicked();
                    cancel = ui.button("Abbrechen").clicked();
                });
            });
        if !open || cancel {
            self.relief = None;
        } else if apply {
            self.build_relief();
        }
    }

    /// The windows of both tools; hidden while something computes.
    pub(super) fn stamp_windows(&mut self, context: &egui::Context) {
        if self.job.is_none() {
            self.stamp_window(context);
            self.relief_window(context);
        }
    }
}
