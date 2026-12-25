//! Solid Builder: the application shell.
//!
//! It owns no geometry algorithms of its own. Its whole job is to wire the four
//! layers together and to turn mouse input into document edits:
//!
//! ```text
//! gb-doc    what the user has        (bodies, transforms, selection, history)
//! gb-kernel what geometry means      (primitives, booleans)
//! gb-io     what enters and leaves   (STL, OBJ, PLY, 3MF, VRML in; 3MF, STL out)
//! gb-view   what the user sees       (offscreen renderer, camera, picking)
//! ```
//!
//! A body can be moved either by dragging its gizmo or by typing into the
//! inspector; both paths write to the same document and produce one undo step.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui;
use eframe::wgpu;

use gb_core::{DMat4, DVec3, EntityId, Progress};
use gb_doc::{Body, Document, Placement, Snapshot};
use gb_view::{Camera, DrawInstance, MeshHandle, SceneRenderer};

mod files;
mod gizmo;
mod style;

use gizmo::{Axis, ScreenGizmo};

/// Grid the gizmo snaps to, in millimetres.
///
/// A coarser snap makes fine adjustment impossible; none at all makes it
/// impossible to hit a round number. One millimetre matches the precision the
/// numeric fields offer.
const SNAP_MM: f64 = 1.0;

/// Width of the left tool rail, in points.
const RAIL_WIDTH: f32 = 104.0;
/// Width of the right inspector, in points.
const INSPECTOR_WIDTH: f32 = 240.0;
/// Height kept free for the status strip below the viewport.
const STATUS_HEIGHT: f32 = 76.0;

/// An axis drag in progress.
///
/// The screen-space direction and scale are captured when the drag starts, so
/// the handle does not drift while the object it belongs to is moving.
struct GizmoDrag {
    axis: Axis,
    direction: egui::Vec2,
    points_per_mm: f32,
    base_translation: DVec3,
    start_pointer: egui::Pos2,
}

/// A drag that slides the selection across the ground plane.
///
/// The grab point is the world position under the pointer when the drag began,
/// so the body follows the cursor instead of jumping on the first frame.
struct GroundDrag {
    grab: DVec3,
    /// Starting translation of every body being moved, so a multi-selection
    /// keeps its internal arrangement.
    bases: Vec<(EntityId, DVec3)>,
}

/// How far a duplicate is offset, in millimetres, so it cannot hide behind the
/// original.
const COPY_OFFSET_MM: f64 = 10.0;

/// Rounding of the scale factor while dragging a corner handle.
const SCALE_STEP: f64 = 0.01;
/// Smallest scale a drag may produce; zero would collapse the body for good.
const MIN_SCALE: f64 = 0.01;
/// How close to a handle, in points, still counts as grabbing it.
const HANDLE_SLACK: f32 = 10.0;
/// Side length of a drawn corner handle, in points.
const HANDLE_SIZE: f32 = 7.0;

/// A drag on one of the four corner handles of the selection frame.
struct ScaleDrag {
    /// Frame centre on screen: the point the drag scales around.
    center: egui::Pos2,
    /// Pointer position when the drag began.
    grab: egui::Pos2,
    /// World centre of the selection, so a multi-selection scales as a group.
    world_center: DVec3,
    bases: Vec<(EntityId, Placement)>,
}

/// UI strings, gathered so a later localisation pass has one place to look.
mod strings {
    pub const TITLE: &str = "Solid Builder";
    pub const PRIMITIVES: &str = "Körper hinzufügen";
    pub const CUBE: &str = "Würfel";
    pub const CYLINDER: &str = "Zylinder";
    pub const SPHERE: &str = "Kugel";
    pub const CONE: &str = "Kegel";
    pub const TORUS: &str = "Torus";
    pub const PYRAMID: &str = "Pyramide";
    pub const WEDGE: &str = "Keil";
    pub const BOOLEANS: &str = "Boolesche Operation (2 Körper wählen)";
    pub const UNION: &str = "Vereinigen";
    pub const SUBTRACT: &str = "Abziehen";
    pub const INTERSECT: &str = "Schnitt";
    pub const BODIES: &str = "Körper";
    pub const POSITION: &str = "Position (mm)";
    pub const ROTATION: &str = "Drehung (Grad)";
    pub const SCALE: &str = "Größe (Faktor)";
    pub const DELETE: &str = "Löschen";
    pub const DUPLICATE: &str = "Duplizieren";
    pub const REPAIR: &str = "Reparieren";
    pub const FRAME: &str = "Einpassen";
    pub const EXPORT: &str = "STL exportieren";
    pub const ADD: &str = "Hinzufügen";
    pub const SAVE: &str = "Speichern";
    pub const SAVE_AS: &str = "Speichern unter";
    pub const INFO: &str = "Modellinfo";
    pub const NEW: &str = "Neu";
    pub const OPEN: &str = "Öffnen";
    pub const UNDO: &str = "Rückgängig";
    pub const REDO: &str = "Wiederholen";
    #[cfg(target_os = "macos")]
    pub const HINT: &str = "Klick: auswählen · Körper ziehen: verschieben · Ecke ziehen: skalieren · leere Fläche ziehen: drehen · Rechts/Mitte: schwenken · Rad: zoomen · ⌫ löschen · ⌘D duplizieren";
    #[cfg(not(target_os = "macos"))]
    pub const HINT: &str = "Klick: auswählen · Körper ziehen: verschieben · Ecke ziehen: skalieren · leere Fläche ziehen: drehen · Rechts/Mitte: schwenken · Rad: zoomen · Entf löschen · Strg+D duplizieren";
}

/// Which primitive a toolbar button adds.
#[derive(Clone, Copy)]
enum Primitive {
    Cube,
    Cylinder,
    Sphere,
    Cone,
    Torus,
    Pyramid,
    Wedge,
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(position) = args.iter().position(|argument| argument == "--screenshot") {
        let path = args
            .get(position + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("solid-builder-screenshot.bmp"));
        return match render_screenshot(&path) {
            Ok(summary) => {
                println!("{summary}");
                Ok(())
            }
            Err(error) => {
                eprintln!("Screenshot fehlgeschlagen: {error}");
                std::process::exit(1);
            }
        };
    }

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([880.0, 560.0])
            .with_title(strings::TITLE),
        ..Default::default()
    };

    eframe::run_native(
        "solid-builder",
        options,
        Box::new(|creation_context| Ok(Box::new(SolidBuilder::new(creation_context)))),
    )
}

struct SolidBuilder {
    document: Document,
    renderer: Option<SceneRenderer>,
    /// GPU handles, parallel to `document.bodies()`.
    handles: Vec<MeshHandle>,
    texture: Option<egui::TextureId>,
    camera: Camera,
    meshes_dirty: bool,
    instances_dirty: bool,
    status: String,
    last_draw_ms: f64,
    /// State before the current numeric-drag began, so a whole drag becomes one
    /// undo step instead of one per frame.
    drag_snapshot: Option<Snapshot>,
    gizmo_drag: Option<GizmoDrag>,
    ground_drag: Option<GroundDrag>,
    scale_drag: Option<ScaleDrag>,
    /// The project file "save" writes to, once there is one.
    project: Option<PathBuf>,
    /// The state on disk, or the start state; anything else is unsaved.
    saved: Snapshot,
    title: String,
    close_confirmed: bool,
    show_info: bool,
}

impl SolidBuilder {
    fn new(creation_context: &eframe::CreationContext<'_>) -> Self {
        assert!(
            creation_context.wgpu_render_state.is_some(),
            "Solid Builder requires the wgpu backend"
        );

        style::apply(&creation_context.egui_ctx);

        let mut app = Self {
            document: Document::new(),
            renderer: None,
            handles: Vec::new(),
            texture: None,
            camera: Camera::default(),
            meshes_dirty: true,
            instances_dirty: true,
            status: String::new(),
            last_draw_ms: 0.0,
            drag_snapshot: None,
            gizmo_drag: None,
            ground_drag: None,
            scale_drag: None,
            project: None,
            saved: Document::new().snapshot(),
            title: String::new(),
            close_confirmed: false,
            show_info: false,
        };

        // A coaxial cube and cylinder, so the very first click on "Abziehen"
        // produces something recognisable.
        let block = app
            .document
            .add(Body::new("Würfel", gb_kernel::cube(DVec3::splat(40.0))));
        app.document.add(
            Body::new("Zylinder", gb_kernel::cylinder(7.0, 60.0, 96))
                .with_color([0.86, 0.58, 0.34]),
        );
        app.document.select_only(block);
        app.saved = app.document.snapshot();
        app.status = "Bereit. Mit Umschalt-Klick mehrere Körper wählen.".to_owned();
        app
    }

    fn add_primitive(&mut self, primitive: Primitive) {
        let (name, mesh) = match primitive {
            Primitive::Cube => (strings::CUBE, gb_kernel::cube(DVec3::splat(40.0))),
            Primitive::Cylinder => (strings::CYLINDER, gb_kernel::cylinder(7.0, 60.0, 96)),
            Primitive::Sphere => (strings::SPHERE, gb_kernel::sphere(20.0, 64, 32)),
            Primitive::Cone => (strings::CONE, gb_kernel::cone(18.0, 0.0, 45.0, 64)),
            Primitive::Torus => (strings::TORUS, gb_kernel::torus(24.0, 8.0, 96, 48)),
            Primitive::Pyramid => (strings::PYRAMID, gb_kernel::pyramid(40.0, 45.0)),
            Primitive::Wedge => (
                strings::WEDGE,
                gb_kernel::wedge(DVec3::new(40.0, 30.0, 25.0)),
            ),
        };

        self.document
            .edit(format!("{name} hinzufügen"), |document| {
                let id = document.add(Body::new(name, mesh));
                document.select_only(id);
            });
        self.meshes_dirty = true;
        self.instances_dirty = true;
        self.status = format!("{name} hinzugefügt");
    }

    fn apply_boolean(&mut self, operation: gb_kernel::Operation) {
        let selection = self.document.selection().to_vec();
        if selection.len() != 2 {
            self.status = "Für eine Boolesche Operation genau zwei Körper wählen".to_owned();
            return;
        }

        let operands: Vec<_> = selection
            .iter()
            .filter_map(|id| self.document.get(*id))
            .map(|body| (body.name.clone(), body.world_mesh()))
            .collect();
        if operands.len() != 2 {
            self.status = "Die Auswahl enthält einen nicht mehr vorhandenen Körper".to_owned();
            return;
        }

        let name = match operation {
            gb_kernel::Operation::Union => "Vereinigung",
            gb_kernel::Operation::Difference => "Differenz",
            gb_kernel::Operation::Intersection => "Schnitt",
        };

        match gb_kernel::apply(
            operation,
            &operands[0].1,
            &operands[1].1,
            &Progress::silent(),
        ) {
            Ok(result) => {
                let triangles = result.triangle_count();
                self.document.edit(name, |document| {
                    for id in &selection {
                        document.remove(*id);
                    }
                    let id = document.add(Body::new(name, result));
                    document.select_only(id);
                });
                self.meshes_dirty = true;
                self.instances_dirty = true;
                self.status = format!("{name}: {triangles} Dreiecke");
            }
            Err(error) => self.status = format!("Fehler: {error}"),
        }
    }

    /// Repairs the selected bodies, or every body when nothing is selected.
    ///
    /// Alignment runs first: hole boundaries are only meaningful once the faces
    /// around them agree on which side is outside.
    ///
    /// A mesh with non-manifold edges is left alone and named in the status
    /// line, because repairing it would need a decision this action cannot make.
    fn repair_selected(&mut self) {
        let targets: Vec<EntityId> = if self.document.selection().is_empty() {
            self.document.bodies().iter().map(|body| body.id).collect()
        } else {
            self.document.selection().to_vec()
        };

        if targets.is_empty() {
            self.status = "Keine Körper vorhanden".to_owned();
            return;
        }

        let mut holes = 0;
        let mut added = 0;
        let mut realigned = 0;
        let mut refused: Vec<String> = Vec::new();

        self.document.edit("Reparieren", |document| {
            for id in &targets {
                let Some(body) = document.get_mut(*id) else {
                    continue;
                };

                let before = body.mesh.topology_report();
                let aligned = match gb_kernel::unify_normals(&body.mesh) {
                    Ok(aligned) => aligned,
                    Err(_) => {
                        refused.push(body.name.clone());
                        continue;
                    }
                };
                let Ok(repaired) = gb_kernel::fill_holes(&aligned) else {
                    refused.push(body.name.clone());
                    continue;
                };

                let after = repaired.topology_report();
                let turned = before
                    .inconsistently_oriented_edges
                    .saturating_sub(after.inconsistently_oriented_edges);
                let growth = repaired
                    .triangle_count()
                    .saturating_sub(body.mesh.triangle_count());

                if turned == 0 && growth == 0 {
                    continue;
                }

                if turned > 0 {
                    realigned += 1;
                }
                if growth > 0 {
                    holes += gb_kernel::boundary_loops(&body.mesh).len();
                    added += growth;
                }
                body.mesh = Arc::new(repaired);
            }
        });

        self.meshes_dirty = true;
        self.instances_dirty = true;

        self.status = if !refused.is_empty() {
            format!(
                "Nicht reparierbar, Kanten von mehr als zwei Dreiecken geteilt: {}",
                refused.join(", ")
            )
        } else if holes == 0 && realigned == 0 {
            "Nichts zu reparieren".to_owned()
        } else {
            format!(
                "{holes} Loch/Löcher geschlossen, {added} Dreiecke ergänzt, {realigned} Körper neu ausgerichtet"
            )
        };
    }

    fn delete_selected(&mut self) {
        let selection = self.document.selection().to_vec();
        if selection.is_empty() {
            self.status = "Nichts ausgewählt".to_owned();
            return;
        }
        self.document.edit("Löschen", |document| {
            for id in selection {
                document.remove(id);
            }
        });
        self.meshes_dirty = true;
        self.instances_dirty = true;
        self.status = "Gelöscht".to_owned();
    }

    /// Imports any supported format. Multiple objects become multiple bodies.
    fn import(&mut self, path: &Path) {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.status = format!("Datei nicht lesbar: {error}");
                return;
            }
        };

        let objects = match gb_io::import(&bytes, path) {
            Ok(objects) => objects,
            Err(error) => {
                self.status = format!("Import fehlgeschlagen: {error}");
                return;
            }
        };

        let file_label = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Import".to_owned());

        let object_count = objects.len();
        let total_triangles: usize = objects
            .iter()
            .map(|object| object.mesh.triangle_count())
            .sum();
        let open: Vec<String> = objects
            .iter()
            .filter(|object| !object.mesh.is_watertight())
            .map(|object| object.name.clone())
            .collect();

        self.document
            .edit(format!("{file_label} importieren"), |document| {
                let mut last = None;
                for object in objects {
                    last = Some(document.add(Body::new(object.name, object.mesh)));
                }
                if let Some(id) = last {
                    document.select_only(id);
                }
            });

        self.meshes_dirty = true;
        self.instances_dirty = true;
        self.camera.frame(&self.document.bounds());

        self.status = if open.is_empty() {
            format!(
                "{object_count} Objekt(e) aus {file_label}: {total_triangles} Dreiecke, wasserdicht"
            )
        } else {
            format!(
                "{object_count} Objekt(e) aus {file_label} importiert, aber nicht wasserdicht: {} — für Booleans unbrauchbar",
                open.join(", ")
            )
        };
    }

    /// Uploads geometry and instance data that changed since the last frame.
    fn sync_gpu(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let Self {
            renderer,
            handles,
            document,
            meshes_dirty,
            instances_dirty,
            ..
        } = self;

        let Some(scene) = renderer.as_mut() else {
            return;
        };

        if *meshes_dirty {
            for handle in handles.drain(..) {
                scene.release_mesh(handle);
            }
            for body in document.bodies() {
                handles.push(scene.upload_mesh(device, &body.mesh));
            }
            *meshes_dirty = false;
            *instances_dirty = true;
        }

        if *instances_dirty {
            let instances: Vec<DrawInstance> = document
                .bodies()
                .iter()
                .zip(handles.iter())
                .map(|(body, handle)| DrawInstance {
                    mesh: *handle,
                    transform: body.transform,
                    // Selection is a colour change on the instance, so picking
                    // it does not touch a single vertex buffer.
                    color: if document.is_selected(body.id) {
                        [0.95, 0.76, 0.32]
                    } else {
                        body.color
                    },
                })
                .collect();
            scene.set_instances(device, queue, &instances);
            *instances_dirty = false;
        }
    }

    /// Right-hand inspector: what the document contains and where it sits.
    fn inspector(&mut self, ui: &mut egui::Ui) {
        ui.heading(strings::BODIES);
        ui.add_space(4.0);

        let shift_held = ui.input(|input| input.modifiers.shift);
        let mut clicked = None;
        for body in self.document.bodies() {
            let selected = self.document.is_selected(body.id);
            let label = format!("{}  ({} Dreiecke)", body.name, body.mesh.triangle_count());
            if ui.selectable_label(selected, label).clicked() {
                clicked = Some(body.id);
            }
        }
        if let Some(id) = clicked {
            if shift_held {
                self.document.toggle_selection(id);
            } else {
                self.document.select_only(id);
            }
            self.instances_dirty = true;
        }

        if self.document.bodies().is_empty() {
            ui.weak("noch keine Körper");
        }

        self.position_editor(ui);

        ui.separator();
        ui.label(format!(
            "Dreiecke gesamt: {}",
            self.document.triangle_count()
        ));
        if let Some((width, height)) = self.renderer.as_ref().and_then(SceneRenderer::size) {
            ui.weak(format!("Viewport: {width} x {height} px"));
        }
    }

    /// Left vertical tool rail: the 3D Builder equivalent of its tab strip.
    ///
    /// Buttons are grouped by intent — create, combine, remove — because that is
    /// the order a model is actually built in, not the order the kernel happens
    /// to expose.
    fn tool_rail(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(strings::PRIMITIVES).strong());

        for (label, primitive) in [
            (strings::CUBE, Primitive::Cube),
            (strings::CYLINDER, Primitive::Cylinder),
            (strings::SPHERE, Primitive::Sphere),
            (strings::CONE, Primitive::Cone),
            (strings::TORUS, Primitive::Torus),
            (strings::PYRAMID, Primitive::Pyramid),
            (strings::WEDGE, Primitive::Wedge),
        ] {
            if ui
                .add_sized([RAIL_WIDTH - 12.0, 26.0], egui::Button::new(label))
                .clicked()
            {
                self.add_primitive(primitive);
            }
        }

        ui.add_space(12.0);
        ui.label(egui::RichText::new(strings::BOOLEANS).strong());
        ui.weak("2 Körper wählen");

        for (label, operation) in [
            (strings::UNION, gb_kernel::Operation::Union),
            (strings::SUBTRACT, gb_kernel::Operation::Difference),
            (strings::INTERSECT, gb_kernel::Operation::Intersection),
        ] {
            if ui
                .add_sized([RAIL_WIDTH - 12.0, 26.0], egui::Button::new(label))
                .clicked()
            {
                self.apply_boolean(operation);
            }
        }

        ui.add_space(12.0);
        if ui
            .add_sized(
                [RAIL_WIDTH - 12.0, 26.0],
                egui::Button::new(strings::REPAIR),
            )
            .clicked()
        {
            self.repair_selected();
        }
        if ui
            .add_sized(
                [RAIL_WIDTH - 12.0, 26.0],
                egui::Button::new(strings::DUPLICATE),
            )
            .clicked()
        {
            self.duplicate_selected();
        }
        if ui
            .add_sized(
                [RAIL_WIDTH - 12.0, 26.0],
                egui::Button::new(strings::DELETE),
            )
            .clicked()
        {
            self.delete_selected();
        }
    }

    /// Top action bar: file and history actions.
    fn action_bar(&mut self, ui: &mut egui::Ui) {
        style::card().show(ui, |ui| {
            // A card only grows to its content; the bar spans the window.
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(strings::TITLE).heading().strong());
                ui.separator();

                if ui.button(strings::NEW).clicked() {
                    self.new_scene();
                }
                if ui.button(strings::OPEN).clicked() {
                    self.open_dialog();
                }
                if ui.button(strings::ADD).clicked() {
                    self.add_dialog();
                }
                if ui.button(strings::SAVE).clicked() {
                    self.save();
                }
                if ui.button(strings::SAVE_AS).clicked() {
                    self.save_as();
                }
                if ui.button(strings::EXPORT).clicked() {
                    self.export_stl();
                }

                ui.separator();

                let undo_label = match self.document.next_undo_description() {
                    Some(description) => format!("Rückgängig: {description}"),
                    None => strings::UNDO.to_owned(),
                };
                if ui
                    .add_enabled(self.document.can_undo(), egui::Button::new(undo_label))
                    .clicked()
                {
                    self.undo();
                }
                if ui
                    .add_enabled(self.document.can_redo(), egui::Button::new(strings::REDO))
                    .clicked()
                {
                    self.redo();
                }

                ui.separator();
                if ui.button(strings::FRAME).clicked() {
                    self.camera.frame(&self.document.bounds());
                }
                if ui.button(strings::INFO).clicked() {
                    self.show_info = !self.show_info;
                }
            });
        });
    }

    /// Bottom strip: the last message plus the numbers worth glancing at.
    fn status_strip(&mut self, ui: &mut egui::Ui) {
        style::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(&self.status);
            ui.horizontal(|ui| {
                ui.weak(format!("{:.2} ms", self.last_draw_ms));
                ui.separator();
                ui.add(
                    egui::Label::new(egui::RichText::new(strings::HINT).small().weak()).truncate(),
                );
            });
        });
    }

    /// The gizmo for the current selection, projected into the viewport.
    fn gizmo_for_selection(&self, rect: egui::Rect) -> Option<ScreenGizmo> {
        if self.document.selection().len() != 1 {
            return None;
        }
        let id = *self.document.selection().first()?;
        let body = self.document.get(id)?;
        ScreenGizmo::project(&self.camera, rect, body.transform.w_axis.truncate())
    }

    /// Starts, applies and finishes an axis drag.
    fn gizmo_interaction(&mut self, rect: egui::Rect, response: &egui::Response) {
        let Some(screen) = self.gizmo_for_selection(rect) else {
            self.gizmo_drag = None;
            return;
        };

        if self.gizmo_drag.is_none() && self.scale_drag.is_none() && response.drag_started() {
            if let Some(pointer) = response.interact_pointer_pos() {
                if let Some(axis) = screen.hit(pointer, HANDLE_SLACK) {
                    if let Some(direction) = screen.direction(axis) {
                        let base_translation = self
                            .document
                            .selection()
                            .first()
                            .and_then(|id| self.document.get(*id))
                            .map(|body| body.transform.w_axis.truncate())
                            .unwrap_or(DVec3::ZERO);

                        self.drag_snapshot = Some(self.document.snapshot());
                        self.gizmo_drag = Some(GizmoDrag {
                            axis,
                            direction,
                            points_per_mm: screen.points_per_mm[axis.index()],
                            base_translation,
                            start_pointer: pointer,
                        });
                    }
                }
            }
        }

        if let Some(drag) = &self.gizmo_drag {
            if let Some(pointer) = response.interact_pointer_pos() {
                let millimetres = gizmo::drag_millimetres(
                    drag.start_pointer,
                    pointer,
                    drag.direction,
                    drag.points_per_mm,
                );
                let translation = gizmo::snapped_translation(
                    drag.base_translation,
                    drag.axis,
                    millimetres,
                    SNAP_MM,
                );

                if let Some(id) = self.document.selection().first().copied() {
                    if let Some(body) = self.document.get_mut(id) {
                        // Only the translation changes; rotation and scale set in
                        // the inspector must survive a drag.
                        let mut placement = body.placement();
                        placement.translation = translation;
                        body.set_placement(placement);
                    }
                }
                self.instances_dirty = true;
            }
        }

        // A whole drag is one undo step, not one per frame.
        // Only an axis drag closes itself here; a corner drag owns the snapshot
        // otherwise, and committing twice would collapse two steps into one.
        if response.drag_stopped() && self.gizmo_drag.take().is_some() {
            if let Some(before) = self.drag_snapshot.take() {
                self.document.commit("Verschieben", before);
            }
        }
    }

    /// Draws the axis handles on top of the rendered image.
    fn paint_gizmo(&self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(screen) = self.gizmo_for_selection(rect) else {
            return;
        };
        let painter = ui.painter();

        for axis in Axis::ALL {
            let slot = axis.index();
            let active = self
                .gizmo_drag
                .as_ref()
                .is_some_and(|drag| drag.axis == axis);
            let width = if active { 4.0 } else { 2.5 };

            painter.line_segment(
                [screen.origin, screen.tips[slot]],
                egui::Stroke::new(width, axis.color()),
            );
            painter.circle_filled(
                screen.tips[slot],
                if active { 6.0 } else { 4.0 },
                axis.color(),
            );
            painter.text(
                screen.tips[slot] + egui::vec2(8.0, -8.0),
                egui::Align2::LEFT_BOTTOM,
                axis.label(),
                egui::FontId::proportional(12.0),
                axis.color(),
            );
        }

        painter.circle_filled(screen.origin, 3.0, egui::Color32::from_gray(220));
    }

    fn undo(&mut self) {
        self.drag_snapshot = None;
        match self.document.undo() {
            Some(description) => {
                self.meshes_dirty = true;
                self.instances_dirty = true;
                self.status = format!("Rückgängig: {description}");
            }
            None => self.status = "Nichts rückgängig zu machen".to_owned(),
        }
    }

    fn redo(&mut self) {
        self.drag_snapshot = None;
        match self.document.redo() {
            Some(description) => {
                self.meshes_dirty = true;
                self.instances_dirty = true;
                self.status = format!("Wiederholt: {description}");
            }
            None => self.status = "Nichts zu wiederholen".to_owned(),
        }
    }

    /// Numeric placement of the selected body: position, rotation and size.
    ///
    /// The gizmo only translates, so a body never leaves this editor's reach:
    /// rotation and scale are typed here and both paths write through
    /// [`gb_doc::Body::set_placement`], which keeps the matrix consistent.
    fn position_editor(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.document.selection().first().copied() else {
            return;
        };
        let mut placement = match self.document.get(id) {
            Some(body) => body.placement(),
            None => return,
        };

        ui.label(strings::POSITION);
        let mut changed = axis_row(ui, &mut placement.translation, 1.0);

        ui.label(strings::ROTATION);
        changed |= axis_row(ui, &mut placement.rotation_degrees, 1.0);

        ui.horizontal(|ui| {
            ui.label(strings::SCALE);
            changed |= ui
                .add(
                    egui::DragValue::new(&mut placement.scale)
                        .speed(0.01)
                        .range(0.01..=1000.0),
                )
                .changed();
        });

        if changed {
            // Snapshot once, before the first change of this interaction, so a
            // whole drag becomes a single undo step instead of one per frame.
            if self.drag_snapshot.is_none() {
                self.drag_snapshot = Some(self.document.snapshot());
            }
            if let Some(body) = self.document.get_mut(id) {
                body.set_placement(placement);
            }
            self.instances_dirty = true;
        }

        let interaction_ended =
            ui.input(|input| input.pointer.any_released() || input.key_released(egui::Key::Enter));
        if interaction_ended {
            if let Some(before) = self.drag_snapshot.take() {
                self.document.commit("Transformieren", before);
            }
        }
    }
}

impl SolidBuilder {
    /// Which body sits under `pointer`, if any.
    ///
    /// The id buffer is already rendered by the draw pass, so this is a
    /// one-texel readback instead of a CPU ray cast over every triangle.
    fn pick_body(
        &self,
        rect: egui::Rect,
        pointer: egui::Pos2,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Option<EntityId> {
        let scene = self.renderer.as_ref()?;
        let (target_width, target_height) = scene.size()?;

        // The render target is in physical pixels, the viewport rect in points.
        let scale_x = target_width as f32 / rect.width().max(1.0);
        let scale_y = target_height as f32 / rect.height().max(1.0);
        let local = pointer - rect.min;
        let x = (local.x * scale_x).max(0.0) as u32;
        let y = (local.y * scale_y).max(0.0) as u32;

        let index = scene.pick(device, queue, x, y)?;
        self.document.bodies().get(index).map(|body| body.id)
    }

    /// Starts a ground-plane drag when the primary drag began on a body.
    ///
    /// A drag on empty space deliberately does nothing here, which leaves it to
    /// the orbit path.
    fn begin_ground_drag(
        &mut self,
        rect: egui::Rect,
        response: &egui::Response,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        let Some(pointer) = response.interact_pointer_pos() else {
            return;
        };
        let Some(id) = self.pick_body(rect, pointer, device, queue) else {
            return;
        };
        let Some(grab) = gizmo::ground_point(&self.camera, rect, pointer) else {
            return;
        };

        // Grabbing an unselected body selects it first, so the gesture always
        // acts on what the user actually grabbed.
        if !self.document.is_selected(id) {
            self.document.select_only(id);
            self.instances_dirty = true;
        }

        let bases = self
            .document
            .selected_bodies()
            .iter()
            .map(|body| (body.id, body.placement().translation))
            .collect();

        self.drag_snapshot = Some(self.document.snapshot());
        self.ground_drag = Some(GroundDrag { grab, bases });
    }

    /// Moves the bodies of the current ground drag with the pointer.
    fn update_ground_drag(&mut self, rect: egui::Rect, response: &egui::Response) {
        let Some(drag) = self.ground_drag.as_ref() else {
            return;
        };
        let Some(pointer) = response.interact_pointer_pos() else {
            return;
        };
        let Some(current) = gizmo::ground_point(&self.camera, rect, pointer) else {
            return;
        };

        // Only the ground plane moves; a body keeps its height.
        let mut offset = current - drag.grab;
        offset.z = 0.0;
        let offset = gizmo::snap_vector(offset, SNAP_MM);

        let moved: Vec<(EntityId, DVec3)> = drag
            .bases
            .iter()
            .map(|(id, base)| (*id, *base + offset))
            .collect();

        for (id, translation) in moved {
            if let Some(body) = self.document.get_mut(id) {
                let mut placement = body.placement();
                placement.translation = translation;
                body.set_placement(placement);
            }
        }
        self.instances_dirty = true;
    }

    /// Copies the selection, offset so the copy is visible.
    fn duplicate_selected(&mut self) {
        let selection = self.document.selection().to_vec();
        if selection.is_empty() {
            self.status = "Nichts ausgewählt".to_owned();
            return;
        }

        self.document.edit("Duplizieren", |document| {
            let mut copies = Vec::with_capacity(selection.len());
            for id in &selection {
                let Some(source) = document.get(*id) else {
                    continue;
                };
                let mut copy = source.clone();
                copy.id = EntityId::next();
                copy.name = format!("{} Kopie", source.name);
                let mut placement = copy.placement();
                placement.translation += DVec3::X * COPY_OFFSET_MM;
                copy.set_placement(placement);
                copies.push(document.add(copy));
            }
            document.set_selection(copies);
        });

        self.meshes_dirty = true;
        self.instances_dirty = true;
        self.status = format!("{} Körper dupliziert", selection.len());
    }

    /// Draws a thin frame around every selected body, like 3D Builder's
    /// selection outline.
    /// Union of the projected bounds of every selected body.
    ///
    /// One frame around the whole selection, like 3D Builder's selection box,
    /// which is also what the corner handles hang off.
    fn selection_frame(&self, rect: egui::Rect) -> Option<egui::Rect> {
        let mut frame: Option<egui::Rect> = None;

        for body in self.document.selected_bodies() {
            let Some(body_rect) = gizmo::bounds_rect(&self.camera, rect, &body.bounds()) else {
                continue;
            };
            frame = Some(match frame {
                Some(existing) => existing.union(body_rect),
                None => body_rect,
            });
        }

        frame
    }

    /// World centre of the selection, the pivot a group scales around.
    fn selection_world_center(&self) -> Option<DVec3> {
        let mut bounds: Option<gb_core::Aabb> = None;

        for body in self.document.selected_bodies() {
            let body_bounds = body.bounds();
            if body_bounds.is_empty() {
                continue;
            }
            bounds = Some(match bounds {
                Some(existing) => existing.union(body_bounds),
                None => body_bounds,
            });
        }

        bounds.map(|bounds| bounds.center())
    }

    /// Starts a scale drag when the press landed on a corner handle.
    fn begin_scale_drag(&mut self, rect: egui::Rect, response: &egui::Response) {
        let Some(frame) = self.selection_frame(rect) else {
            return;
        };
        let Some(pointer) = response.interact_pointer_pos() else {
            return;
        };
        if gizmo::corner_hit(frame.expand(3.0), pointer, HANDLE_SLACK).is_none() {
            return;
        }
        let Some(world_center) = self.selection_world_center() else {
            return;
        };

        let bases = self
            .document
            .selected_bodies()
            .iter()
            .map(|body| (body.id, body.placement()))
            .collect();

        self.drag_snapshot = Some(self.document.snapshot());
        self.scale_drag = Some(ScaleDrag {
            center: frame.center(),
            grab: pointer,
            world_center,
            bases,
        });
    }

    /// Scales the selection by the ratio the pointer has travelled.
    fn update_scale_drag(&mut self, response: &egui::Response) {
        let Some(drag) = self.scale_drag.as_ref() else {
            return;
        };
        let Some(pointer) = response.interact_pointer_pos() else {
            return;
        };

        let factor = gizmo::snap_scale(
            gizmo::scale_factor(drag.grab, pointer, drag.center),
            SCALE_STEP,
            MIN_SCALE,
        );

        let scaled: Vec<(EntityId, Placement)> = drag
            .bases
            .iter()
            .map(|(id, base)| {
                let mut placement = *base;
                placement.scale = (base.scale * factor).max(MIN_SCALE);
                // A group scales about its own centre, so its members keep their
                // arrangement instead of drifting towards the world origin.
                placement.translation =
                    drag.world_center + (base.translation - drag.world_center) * factor;
                (*id, placement)
            })
            .collect();

        for (id, placement) in scaled {
            if let Some(body) = self.document.get_mut(id) {
                body.set_placement(placement);
            }
        }
        self.instances_dirty = true;
    }

    /// Draws the selection box and its four corner handles.
    fn paint_selection(&self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(frame) = self.selection_frame(rect) else {
            return;
        };
        let frame = frame.expand(3.0);
        let painter = ui.painter();

        painter.rect_stroke(
            frame,
            egui::CornerRadius::same(3),
            egui::Stroke::new(1.5, style::ACCENT),
            egui::StrokeKind::Middle,
        );

        // The handles are the whole point, so they are filled and slightly
        // larger than the frame line.
        for corner in gizmo::corners(frame) {
            let handle = egui::Rect::from_center_size(corner, egui::Vec2::splat(HANDLE_SIZE));
            painter.rect_filled(handle, egui::CornerRadius::same(2), style::ACCENT);
            painter.rect_stroke(
                handle,
                egui::CornerRadius::same(2),
                egui::Stroke::new(1.0, egui::Color32::from_rgb(0x0d, 0x10, 0x14)),
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// One row of three drag fields, for a vector-valued property.
fn axis_row(ui: &mut egui::Ui, value: &mut DVec3, speed: f64) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        changed |= ui
            .add(egui::DragValue::new(&mut value.x).speed(speed))
            .changed();
        changed |= ui
            .add(egui::DragValue::new(&mut value.y).speed(speed))
            .changed();
        changed |= ui
            .add(egui::DragValue::new(&mut value.z).speed(speed))
            .changed();
    });
    changed
}

impl eframe::App for SolidBuilder {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let Some(render_state) = frame.wgpu_render_state() else {
            return;
        };
        let device = render_state.device.clone();
        let queue = render_state.queue.clone();
        let context = ui.ctx().clone();

        // Redo is checked first: with Shift held, the plain Cmd+Z pattern must
        // not swallow the keystroke.
        let redo_pressed = context.input_mut(|input| {
            input.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            )
        });
        let undo_pressed =
            context.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z));
        let command = egui::Modifiers::COMMAND;
        // As with redo, the shifted variant has to be consumed first.
        if context
            .input_mut(|input| input.consume_key(command | egui::Modifiers::SHIFT, egui::Key::S))
        {
            self.save_as();
        } else if context.input_mut(|input| input.consume_key(command, egui::Key::S)) {
            self.save();
        }
        if context.input_mut(|input| input.consume_key(command, egui::Key::O)) {
            self.open_dialog();
        }

        if redo_pressed {
            self.redo();
        } else if undo_pressed {
            self.undo();
        }

        let delete_pressed = context.input_mut(|input| {
            input.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
                || input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
        });
        if delete_pressed {
            self.delete_selected();
        }

        if context.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::D)) {
            self.duplicate_selected();
        }

        if context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.document.clear_selection();
            self.instances_dirty = true;
        }

        ui.vertical(|ui| {
            self.action_bar(ui);
            ui.separator();

            // The row gets a fixed height: its vertical separators would
            // otherwise stretch to the window edge and push the status strip out.
            let row = egui::vec2(
                ui.available_width(),
                (ui.available_height() - STATUS_HEIGHT).max(200.0),
            );
            let layout = egui::Layout::left_to_right(egui::Align::Min);
            ui.allocate_ui_with_layout(row, layout, |ui| {
                ui.set_height(row.y);
                ui.vertical(|ui| {
                    ui.set_width(RAIL_WIDTH);
                    self.tool_rail(ui);
                });

                ui.separator();

                let available = ui.available_size();
                // The inspector is laid out after the viewport so it sits on the
                // right; the viewport therefore has to leave room for it.
                let viewport_width = (available.x - INSPECTOR_WIDTH - 12.0).max(200.0);
                let pixels_per_point = context.pixels_per_point();
                // The render target must match the rect the texture is painted
                // into, otherwise the projection is stretched horizontally.
                let width = ((viewport_width * pixels_per_point) as u32).max(1);
                let height = ((available.y * pixels_per_point) as u32).max(1);

                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(viewport_width, available.y),
                    egui::Sense::click_and_drag(),
                );

                // Corner handles take precedence: resizing with the mouse must
                // not be stolen by the move gesture.
                if response.drag_started_by(egui::PointerButton::Primary) {
                    self.begin_scale_drag(rect, &response);
                }

                self.gizmo_interaction(rect, &response);

                // 3D Builder separates the two primary-button gestures by where
                // the drag begins: on a body it slides the selection across the
                // ground plane, on empty space it orbits the camera.
                if self.gizmo_drag.is_none() && self.scale_drag.is_none() {
                    if response.drag_started_by(egui::PointerButton::Primary) {
                        self.begin_ground_drag(rect, &response, &device, &queue);
                    }
                    if response.dragged_by(egui::PointerButton::Primary) {
                        self.update_ground_drag(rect, &response);
                    }
                }

                if self.scale_drag.is_some() && response.dragged_by(egui::PointerButton::Primary) {
                    self.update_scale_drag(&response);
                }

                // Each gesture names its own undo step; whichever drag was
                // active owns the snapshot that was taken when it started.
                if response.drag_stopped() {
                    if self.scale_drag.take().is_some() {
                        if let Some(before) = self.drag_snapshot.take() {
                            self.document.commit("Skalieren", before);
                        }
                    } else if self.ground_drag.take().is_some()
                        && let Some(before) = self.drag_snapshot.take()
                    {
                        self.document.commit("Verschieben", before);
                    }
                }

                // Orbiting is suppressed while a body or a handle is being
                // dragged, otherwise the same gesture would move the camera too.
                if self.gizmo_drag.is_none()
                    && self.ground_drag.is_none()
                    && self.scale_drag.is_none()
                    && response.dragged_by(egui::PointerButton::Primary)
                {
                    let delta = context.input(|input| input.pointer.delta());
                    self.camera.orbit(delta.x, delta.y);
                }
                if response.dragged_by(egui::PointerButton::Middle)
                    || response.dragged_by(egui::PointerButton::Secondary)
                {
                    let delta = context.input(|input| input.pointer.delta());
                    self.camera.pan(delta.x, delta.y);
                }
                if response.hovered() {
                    let scroll = context.input(|input| input.smooth_scroll_delta.y);
                    if scroll != 0.0 {
                        self.camera.zoom(scroll);
                    }
                }

                // Dropped files arrive as handle objects; only the path is needed
                // because `gb_io` reads from the file system.
                let dropped: Vec<PathBuf> = context.input(|input| {
                    input
                        .raw
                        .dropped_files
                        .iter()
                        .map(|file| file.path().to_path_buf())
                        .collect()
                });
                for path in dropped {
                    self.import(&path);
                }

                if self.renderer.is_none() {
                    self.renderer = Some(SceneRenderer::new(&device));
                    self.camera.frame(&self.document.bounds());
                    self.meshes_dirty = true;
                    self.instances_dirty = true;
                }

                self.sync_gpu(&device, &queue);

                let started = Instant::now();
                if let Some(scene) = self.renderer.as_mut() {
                    scene.render(&device, &queue, width, height, &self.camera);
                }
                self.last_draw_ms = started.elapsed().as_secs_f64() * 1000.0;

                if let Some(view) = self.renderer.as_ref().and_then(SceneRenderer::color_view) {
                    let mut egui_renderer = render_state.renderer.write();
                    match self.texture {
                        None => {
                            self.texture = Some(egui_renderer.register_native_texture(
                                &device,
                                view,
                                wgpu::FilterMode::Linear,
                            ));
                        }
                        Some(id) => {
                            egui_renderer.update_egui_texture_from_wgpu_texture(
                                &device,
                                view,
                                wgpu::FilterMode::Linear,
                                id,
                            );
                        }
                    }
                }

                if let Some(id) = self.texture {
                    ui.painter().image(
                        id,
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                    // A quiet border ties the viewport to the card language
                    // without competing with the model.
                    ui.painter().rect_stroke(
                        rect,
                        egui::CornerRadius::same(12),
                        egui::Stroke::new(1.0, style::ACCENT_SOFT),
                        egui::StrokeKind::Inside,
                    );
                }

                self.paint_gizmo(ui, rect);
                self.paint_selection(ui, rect);

                if response.clicked() {
                    let shift = context.input(|input| input.modifiers.shift);
                    let picked = response
                        .interact_pointer_pos()
                        .and_then(|pointer| self.pick_body(rect, pointer, &device, &queue));

                    match picked {
                        Some(id) if shift => self.document.toggle_selection(id),
                        Some(id) => self.document.select_only(id),
                        None => self.document.clear_selection(),
                    }
                    self.instances_dirty = true;
                }

                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(INSPECTOR_WIDTH);
                    self.inspector(ui);
                });

                context.request_repaint();
            });

            ui.separator();
            self.status_strip(ui);
        });

        self.model_info(&context);
        self.window_upkeep(&context);
    }
}

/// Renders the demo scene offscreen and writes it as a 24-bit BMP.
///
/// This exists because "the window opened" is not evidence that anything was
/// drawn. It uses the exact same renderer and draw path as the interactive
/// window, so a black or empty image here means the viewport is broken.
fn render_screenshot(path: &Path) -> Result<String, String> {
    const WIDTH: u32 = 1100;
    const HEIGHT: u32 = 720;

    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|error| format!("kein GPU-Adapter: {error}"))?;

    let info = adapter.get_info();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("screenshot device"),
        ..Default::default()
    }))
    .map_err(|error| format!("kein GPU-Gerät: {error}"))?;

    let mut scene = SceneRenderer::new(&device);

    // The middle pair is the boolean demo; the four around it are the primitives
    // that only exist in the tool rail, so a screenshot covers all of them.
    let block = gb_kernel::cube(DVec3::splat(40.0));
    let bore = gb_kernel::cylinder(7.0, 60.0, 96);
    let parts = [
        (
            gb_kernel::cone(18.0, 0.0, 45.0, 64),
            -70.0,
            [0.74, 0.62, 0.62],
        ),
        (
            gb_kernel::torus(24.0, 8.0, 96, 48),
            70.0,
            [0.62, 0.74, 0.66],
        ),
        (gb_kernel::pyramid(40.0, 45.0), -140.0, [0.70, 0.70, 0.60]),
        (
            gb_kernel::wedge(DVec3::new(40.0, 30.0, 25.0)),
            140.0,
            [0.64, 0.66, 0.78],
        ),
    ];

    let block_handle = scene.upload_mesh(&device, &block);
    let bore_handle = scene.upload_mesh(&device, &bore);
    let mut instances = vec![
        DrawInstance {
            mesh: block_handle,
            transform: DMat4::IDENTITY,
            color: [0.62, 0.66, 0.74],
        },
        DrawInstance {
            mesh: bore_handle,
            transform: DMat4::IDENTITY,
            color: [0.86, 0.58, 0.34],
        },
    ];
    let mut visible = block.bounds().union(bore.bounds());

    for (mesh, offset_x, color) in parts {
        let transform = DMat4::from_translation(DVec3::new(offset_x, 0.0, 0.0));
        visible = visible.union(mesh.transformed(transform).bounds());
        let handle = scene.upload_mesh(&device, &mesh);
        instances.push(DrawInstance {
            mesh: handle,
            transform,
            color,
        });
    }

    scene.set_instances(&device, &queue, &instances);

    let mut camera = Camera::default();
    camera.frame(&visible);
    scene.render(&device, &queue, WIDTH, HEIGHT, &camera);

    let texture = scene
        .color_texture()
        .ok_or_else(|| "kein Color-Target vorhanden".to_owned())?;

    let unpadded_bytes_per_row = WIDTH * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;

    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("screenshot readback"),
        size: u64::from(padded_bytes_per_row) * u64::from(HEIGHT),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("screenshot encoder"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(HEIGHT),
            },
        },
        wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);

    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    });
    receiver
        .recv()
        .map_err(|error| format!("Readback abgebrochen: {error}"))?
        .map_err(|error| format!("Readback fehlgeschlagen: {error}"))?;

    let data = slice
        .get_mapped_range()
        .map_err(|error| format!("gemappter Bereich nicht lesbar: {error}"))?;

    // Picking is verified here as well: an id buffer that is never written, or
    // a depth test that resolves the wrong object, both show up as "nothing
    // under the centre pixel" while the colour image still looks correct.
    let centre = (WIDTH / 2, HEIGHT / 2);
    let picked = scene.pick(&device, &queue, centre.0, centre.1);
    if picked.is_none() {
        return Err(format!(
            "Picking findet unter der Bildmitte kein Objekt (Pixel {centre:?})"
        ));
    }

    let covered = count_covered_pixels(&data, padded_bytes_per_row as usize, WIDTH, HEIGHT);
    write_bmp(path, &data, padded_bytes_per_row as usize, WIDTH, HEIGHT)
        .map_err(|error| format!("BMP schreiben fehlgeschlagen: {error}"))?;
    drop(data);
    buffer.unmap();

    let total = u64::from(WIDTH) * u64::from(HEIGHT);
    Ok(format!(
        "Screenshot: {} ({}x{}, {:?}, {:.1}% der Pixel vom Modell bedeckt, Picking in der Mitte: Objekt #{:?})",
        path.display(),
        WIDTH,
        HEIGHT,
        info.backend,
        covered as f64 * 100.0 / total as f64,
        picked.map(|index| index + 1),
    ))
}

/// Fraction of pixels that differ from the top-left background pixel.
///
/// A blank or fully background image reports `0`, which is exactly the failure
/// this whole mode is meant to catch.
fn count_covered_pixels(data: &[u8], row_stride: usize, width: u32, height: u32) -> usize {
    let background = [data[0], data[1], data[2]];
    let mut covered = 0;

    for y in 0..height as usize {
        let row = &data[y * row_stride..y * row_stride + width as usize * 4];
        for pixel in row.chunks_exact(4) {
            let differs = (0..3).any(|channel| pixel[channel].abs_diff(background[channel]) > 10);
            if differs {
                covered += 1;
            }
        }
    }

    covered
}

fn write_bmp(
    path: &Path,
    data: &[u8],
    row_stride: usize,
    width: u32,
    height: u32,
) -> std::io::Result<()> {
    let row_bytes = width as usize * 3;
    let padding = (4 - row_bytes % 4) % 4;
    let image_size = (row_bytes + padding) * height as usize;
    let file_size = 54 + image_size;

    let mut out = Vec::with_capacity(file_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(image_size as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    // BMP rows run bottom-up and store BGR.
    for y in (0..height as usize).rev() {
        let row = &data[y * row_stride..y * row_stride + width as usize * 4];
        for pixel in row.chunks_exact(4) {
            out.push(pixel[2]);
            out.push(pixel[1]);
            out.push(pixel[0]);
        }
        out.extend(std::iter::repeat_n(0u8, padding));
    }

    std::fs::write(path, out)
}
