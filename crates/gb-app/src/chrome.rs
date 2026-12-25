//! Everything around the viewport: tabs and tools, object list, transform bar
//! and status line.

use eframe::egui::{
    self, Align, CornerRadius, Layout, Response, RichText, Role, Sense, TextStyle, Ui, WidgetInfo,
    vec2,
};
use gb_core::DVec3;

use super::icons::Icon;
use super::{Primitive, SolidBuilder};

/// The tool groups in the header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Insert,
    Object,
    Edit,
    View,
}

/// What the transform bar edits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Move,
    Rotate,
    Scale,
}

const ICON_SIZE: f32 = 18.0;

/// A flat button with an icon and, unless `label` is empty, a text. `name` is
/// what the tooltip and screen readers say.
fn tool(ui: &mut Ui, icon: Icon, label: &str, name: &str, enabled: bool, on: bool) -> Response {
    let font = TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, ui.visuals().text_color());
    let gap = if label.is_empty() { 0.0 } else { 7.0 };
    let size = vec2(
        ICON_SIZE + gap + galley.size().x + 16.0,
        ui.spacing().interact_size.y + 6.0,
    );
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));

    let visuals = ui.visuals();
    let fill = if on {
        Some(visuals.selection.bg_fill)
    } else if enabled && response.hovered() {
        Some(visuals.widgets.inactive.bg_fill)
    } else {
        None
    };
    let color = if enabled {
        visuals.text_color()
    } else {
        visuals.weak_text_color().gamma_multiply(0.6)
    };
    let radius: CornerRadius = visuals.widgets.inactive.corner_radius;
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, radius, fill);
    }
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 8.0 + ICON_SIZE / 2.0, rect.center().y),
        vec2(ICON_SIZE, ICON_SIZE),
    );
    icon.paint(ui.painter(), icon_rect, color);
    let text_at = egui::pos2(
        icon_rect.right() + gap,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter()
        .galley_with_override_text_color(text_at, galley, color);

    if label.is_empty() || label != name {
        response.on_hover_text(name)
    } else {
        response
    }
}

impl SolidBuilder {
    /// File actions, tabs and history in one row, the tools of the tab below.
    pub(super) fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if tool(ui, Icon::New, "", "Neue Szene", true, false).clicked() {
                self.new_scene();
            }
            if tool(ui, Icon::Open, "", "Öffnen", true, false).clicked() {
                self.open_dialog();
            }
            if tool(ui, Icon::Save, "", "Speichern", true, false).clicked() {
                self.save();
            }
            if tool(ui, Icon::SaveAs, "", "Speichern unter", true, false).clicked() {
                self.save_as();
            }
            if tool(ui, Icon::Export, "", "STL exportieren", true, false).clicked() {
                self.export_stl();
            }
            ui.separator();

            for (tab, label) in [
                (Tab::Insert, "Einfügen"),
                (Tab::Object, "Objekt"),
                (Tab::Edit, "Bearbeiten"),
                (Tab::View, "Ansicht"),
            ] {
                let text = RichText::new(label).text_style(TextStyle::Heading);
                if ui.selectable_label(self.tab == tab, text).clicked() {
                    self.tab = tab;
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if tool(ui, Icon::Info, "", "Modellinfo", true, self.show_info).clicked() {
                    self.show_info = !self.show_info;
                }
                let redo = self.document.can_redo();
                if tool(ui, Icon::Redo, "", "Wiederholen", redo, false).clicked() {
                    self.redo();
                }
                let undo = match self.document.next_undo_description() {
                    Some(description) => format!("Rückgängig: {description}"),
                    None => "Rückgängig".to_owned(),
                };
                let can_undo = self.document.can_undo();
                if tool(ui, Icon::Undo, "", &undo, can_undo, false).clicked() {
                    self.undo();
                }
            });
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| self.tools(ui));
    }

    fn tools(&mut self, ui: &mut Ui) {
        let selected = self.document.selection().len();
        match self.tab {
            Tab::Insert => {
                if tool(ui, Icon::Add, "Datei", "Datei", true, false).clicked() {
                    self.add_dialog();
                }
                ui.separator();
                for (icon, primitive) in [
                    (Icon::Cube, Primitive::Cube),
                    (Icon::Cylinder, Primitive::Cylinder),
                    (Icon::Pyramid, Primitive::Pyramid),
                    (Icon::Cone, Primitive::Cone),
                    (Icon::Sphere, Primitive::Sphere),
                    (Icon::Wedge, Primitive::Wedge),
                    (Icon::Ring, Primitive::Torus),
                    (Icon::Hexagon, Primitive::Hexagon),
                    (Icon::Tetrahedron, Primitive::Tetrahedron),
                ] {
                    let label = primitive.label();
                    if tool(ui, icon, label, label, true, false).clicked() {
                        self.add_primitive(primitive);
                    }
                }
            }
            Tab::Object => {
                let any = selected > 0;
                if tool(ui, Icon::Copy, "Kopieren", "Kopieren", any, false).clicked() {
                    self.copy_selected(ui.ctx());
                }
                if tool(ui, Icon::Cut, "Ausschneiden", "Ausschneiden", any, false).clicked() {
                    self.cut_selected(ui.ctx());
                }
                let filled = !self.clipboard.is_empty();
                if tool(ui, Icon::Paste, "Einfügen", "Einfügen", filled, false).clicked() {
                    self.paste_clipboard();
                }
                if tool(
                    ui,
                    Icon::Duplicate,
                    "Duplizieren",
                    "Duplizieren",
                    any,
                    false,
                )
                .clicked()
                {
                    self.duplicate_selected();
                }
                if tool(ui, Icon::Delete, "Löschen", "Löschen", any, false).clicked() {
                    self.delete_selected();
                }
                ui.separator();
                let several = selected > 1;
                if tool(ui, Icon::Group, "Gruppieren", "Gruppieren", several, false).clicked() {
                    self.group_selected();
                }
                let grouped = self
                    .document
                    .selected_bodies()
                    .iter()
                    .any(|body| body.group.is_some());
                let name = "Gruppierung aufheben";
                if tool(ui, Icon::Ungroup, "Auflösen", name, grouped, false).clicked() {
                    self.ungroup_selected();
                }
                ui.separator();
                let bodies = !self.document.is_empty();
                if tool(ui, Icon::Repair, "Reparieren", "Reparieren", bodies, false).clicked() {
                    self.repair_selected();
                }
                let name = "Einrasten beim Verschieben";
                if tool(ui, Icon::Snap, "Einrasten", name, true, self.snapping).clicked() {
                    self.snapping = !self.snapping;
                }
            }
            Tab::Edit => {
                let pair = selected == 2;
                for (icon, label, operation) in [
                    (Icon::Union, "Zusammenführen", gb_kernel::Operation::Union),
                    (
                        Icon::Intersect,
                        "Überschneiden",
                        gb_kernel::Operation::Intersection,
                    ),
                    (
                        Icon::Subtract,
                        "Subtrahieren",
                        gb_kernel::Operation::Difference,
                    ),
                ] {
                    if tool(ui, icon, label, label, pair, false).clicked() {
                        self.apply_boolean(operation);
                    }
                }
                if !pair {
                    ui.weak("Dafür genau zwei Objekte wählen (Umschalt-Klick).");
                }
            }
            Tab::View => {
                if tool(ui, Icon::Center, "Zentrieren", "Zentrieren", true, false).clicked() {
                    self.camera.frame(&self.document.bounds());
                }
                if tool(ui, Icon::Grid, "Raster", "Raster", true, self.show_grid).clicked() {
                    self.show_grid = !self.show_grid;
                }
            }
        }
    }

    /// The object list.
    pub(super) fn object_list(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.label(RichText::new("Objekte").text_style(TextStyle::Heading));
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("Alle").clicked() {
                self.document.select_all();
                self.instances_dirty = true;
            }
            if ui.small_button("Keine").clicked() {
                self.document.clear_selection();
                self.instances_dirty = true;
            }
            if ui.small_button("Umkehren").clicked() {
                self.document.invert_selection();
                self.instances_dirty = true;
            }
            ui.toggle_value(&mut self.multi_select, "Mehrfach")
                .on_hover_text("Klicks sammeln Objekte, ohne Umschalt zu halten");
        });
        ui.add_space(2.0);

        let shift = ui.input(|input| input.modifiers.shift);
        let mut clicked = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                for body in self.document.bodies() {
                    let selected = self.document.is_selected(body.id);
                    // Members of a group are marked in the list.
                    let name = if body.group.is_some() {
                        format!("{}  (Gruppe)", body.name)
                    } else {
                        body.name.clone()
                    };
                    if ui.selectable_label(selected, name).clicked() {
                        clicked = Some(body.id);
                    }
                }
            });
            if self.document.is_empty() {
                ui.weak("Noch keine Objekte");
            }
        });

        if let Some(id) = clicked {
            self.document.click(id, shift || self.multi_select);
            self.instances_dirty = true;
        }
    }

    pub(super) fn status_line(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&self.status).small());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("Bedienung").small().weak())
                    .on_hover_text(super::strings::HINT.replace(" · ", "\n"));
                ui.label(
                    RichText::new(format!("{} Dreiecke", self.document.triangle_count()))
                        .small()
                        .weak(),
                );
            });
        });
    }

    /// Mode switch and numbers, floating over the lower edge of the viewport.
    pub(super) fn transform_bar(&mut self, context: &egui::Context, viewport: egui::Rect) {
        if self.document.selection().is_empty() {
            return;
        }
        egui::Area::new(egui::Id::unique("transform-bar"))
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(viewport.center_bottom() - vec2(0.0, 14.0))
            .show(context, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (mode, icon, name) in [
                            (Mode::Move, Icon::Move, "Verschieben"),
                            (Mode::Rotate, Icon::Rotate, "Drehen"),
                            (Mode::Scale, Icon::Scale, "Skalieren"),
                        ] {
                            if tool(ui, icon, "", name, true, self.mode == mode).clicked() {
                                self.mode = mode;
                            }
                        }
                        ui.separator();
                        self.transform_fields(ui);
                    });
                });
            });
    }

    /// Numbers of the first selected object.
    fn transform_fields(&mut self, ui: &mut Ui) {
        let Some(id) = self.document.selection().first().copied() else {
            return;
        };
        let Some(mut placement) = self.document.get(id).map(|body| body.placement()) else {
            return;
        };

        let changed = match self.mode {
            Mode::Move => axis_fields(ui, &mut placement.translation, " mm"),
            Mode::Rotate => axis_fields(ui, &mut placement.rotation_degrees, "°"),
            Mode::Scale => {
                let before = placement.scale * 100.0;
                let mut percent = before;
                let changed = axis_fields(ui, &mut percent, " %");
                ui.checkbox(&mut self.lock_aspect, "Verhältnis");
                if changed {
                    // With the lock the other axes follow the one that changed.
                    if self.lock_aspect {
                        let factor = [percent.x, percent.y, percent.z]
                            .into_iter()
                            .zip([before.x, before.y, before.z])
                            .find(|(new, old)| new != old)
                            .map_or(1.0, |(new, old)| new / old);
                        percent = before * factor;
                    }
                    placement.scale = percent.max(DVec3::splat(1.0)) / 100.0;
                }
                changed
            }
        };

        if changed {
            // One undo step for a whole drag, not one per frame.
            if self.drag_snapshot.is_none() {
                self.drag_snapshot = Some(self.document.snapshot());
            }
            if let Some(body) = self.document.get_mut(id) {
                body.set_placement(placement);
            }
            self.instances_dirty = true;
        }

        let ended =
            ui.input(|input| input.pointer.any_released() || input.key_released(egui::Key::Enter));
        if ended && let Some(before) = self.drag_snapshot.take() {
            self.document.commit("Transformieren", before);
        }
    }
}

/// Three labelled drag fields for a vector.
fn axis_fields(ui: &mut Ui, value: &mut DVec3, suffix: &str) -> bool {
    let mut changed = false;
    for (label, part) in [
        ("X", &mut value.x),
        ("Y", &mut value.y),
        ("Z", &mut value.z),
    ] {
        ui.weak(label);
        // Adding zero turns a "-0" from the matrix maths into "0".
        *part += 0.0;
        changed |= ui
            .add(egui::DragValue::new(part).max_decimals(2).suffix(suffix))
            .changed();
    }
    changed
}
