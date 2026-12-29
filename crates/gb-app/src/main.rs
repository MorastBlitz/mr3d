//! Mr.3D: the application shell.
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

// A finished Windows program opens without a console window behind it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui;
use eframe::wgpu;

use gb_core::{DMat4, DVec3, EntityId, Unit};
use gb_doc::{Body, Document, Snapshot};
use gb_view::{Camera, Display, DrawInstance, MeshHandle, SceneRenderer};

mod chrome;
mod drag;
mod edit;
mod files;
mod gizmo;
mod icons;
mod measure;
mod stamp;
mod style;

/// Width of the object list, in points.
const OBJECT_LIST_WIDTH: f32 = 190.0;

/// How far a duplicate is offset, in millimetres, so it cannot hide behind the
/// original.
const COPY_OFFSET_MM: f64 = 10.0;

/// Strings shared between modules.
mod strings {
    pub const TITLE: &str = "Mr.3D";
    #[cfg(target_os = "macos")]
    pub const HINT: &str = "Klick: auswählen · Körper ziehen: verschieben · Ecke ziehen: skalieren · leere Fläche ziehen: drehen · Rechts/Mitte: schwenken · Rad: zoomen · ⌥: ohne Einrasten ziehen · ⌫ löschen · ⌘D duplizieren · ⌘C, X, V · ⌘A alles wählen";
    #[cfg(not(target_os = "macos"))]
    pub const HINT: &str = "Klick: auswählen · Körper ziehen: verschieben · Ecke ziehen: skalieren · leere Fläche ziehen: drehen · Rechts/Mitte: schwenken · Rad: zoomen · Alt: ohne Einrasten ziehen · Entf löschen · Strg+D duplizieren · Strg+C, X, V · Strg+A alles wählen";
}

/// The body lifted so that it rests on the floor.
fn standing(body: Body) -> Body {
    let lift = -body.bounds().min.z;
    body.with_transform(DMat4::from_translation(DVec3::Z * lift))
}

/// Short name of a unit the interface offers.
fn unit_label(unit: Unit) -> &'static str {
    match unit {
        Unit::Centimeter => "cm",
        Unit::Inch => "Zoll",
        _ => "mm",
    }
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
    Hexagon,
    Tetrahedron,
}

impl Primitive {
    fn label(self) -> &'static str {
        match self {
            Self::Cube => "Würfel",
            Self::Cylinder => "Zylinder",
            Self::Sphere => "Kugel",
            Self::Cone => "Kegel",
            Self::Torus => "Ring",
            Self::Pyramid => "Pyramide",
            Self::Wedge => "Keil",
            Self::Hexagon => "Sechseck",
            Self::Tetrahedron => "Tetraeder",
        }
    }
}

/// Without an answer here eframe shows its own logo.
fn window_icon() -> egui::IconData {
    // On macOS the empty icon means "keep the one from the app bundle".
    if cfg!(target_os = "macos") {
        return egui::IconData::default();
    }
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default()
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(position) = args.iter().position(|argument| argument == "--screenshot") {
        let path = args
            .get(position + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("mr3d-screenshot.bmp"));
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
            .with_title(strings::TITLE)
            .with_icon(window_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "mr3d",
        options,
        Box::new(|creation_context| Ok(Box::new(Mr3d::new(creation_context)))),
    )
}

struct Mr3d {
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
    drag: Option<drag::Drag>,
    /// Dragged bodies jump flush against others.
    snapping: bool,
    /// Typed scaling keeps the proportions.
    lock_aspect: bool,
    clipboard: Vec<Body>,
    /// The project file "save" writes to, once there is one.
    project: Option<PathBuf>,
    /// The state on disk, or the start state; anything else is unsaved.
    saved: Snapshot,
    title: String,
    close_confirmed: bool,
    show_info: bool,
    tab: chrome::Tab,
    mode: chrome::Mode,
    show_grid: bool,
    /// Clicks add to the selection without holding a key.
    multi_select: bool,
    /// Unit of the numbers shown; the document itself is in millimetres.
    unit: Unit,
    /// Scale fields show sizes instead of percentages.
    absolute_scale: bool,
    display: Display,
    smooth_shading: bool,
    measure: Option<measure::Measure>,
    /// The editing tool whose window is open.
    tool: Option<edit::Tool>,
    /// A computation running in the background.
    job: Option<edit::Job>,
    stamp: Option<stamp::Stamp>,
    relief: Option<stamp::Relief>,
    /// Installed fonts, read when first needed.
    fonts: Option<Vec<gb_io::font::Font>>,
    shadows: bool,
    reflections: bool,
}

impl Mr3d {
    fn new(creation_context: &eframe::CreationContext<'_>) -> Self {
        assert!(
            creation_context.wgpu_render_state.is_some(),
            "Mr.3D requires the wgpu backend"
        );

        style::apply(&creation_context.egui_ctx);
        // Follows the system; the variable exists to check both looks.
        match std::env::var("MR3D_THEME").as_deref() {
            Ok("light") => creation_context.egui_ctx.set_theme(egui::Theme::Light),
            Ok("dark") => creation_context.egui_ctx.set_theme(egui::Theme::Dark),
            _ => {}
        }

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
            drag: None,
            snapping: true,
            lock_aspect: true,
            clipboard: Vec::new(),
            project: None,
            saved: Document::new().snapshot(),
            title: String::new(),
            close_confirmed: false,
            show_info: false,
            tab: chrome::Tab::default(),
            mode: chrome::Mode::default(),
            show_grid: true,
            multi_select: false,
            unit: Unit::Millimeter,
            absolute_scale: false,
            display: Display::Solid,
            smooth_shading: true,
            measure: None,
            tool: None,
            job: None,
            stamp: None,
            relief: None,
            fonts: None,
            shadows: true,
            reflections: true,
        };

        // A coaxial cube and cylinder, so the very first click on "Abziehen"
        // produces something recognisable.
        let block = app.document.add(standing(Body::new(
            "Würfel",
            gb_kernel::cube(DVec3::splat(40.0)),
        )));
        app.document.add(standing(Body::new(
            "Zylinder",
            gb_kernel::cylinder(7.0, 60.0, 96),
        )));
        app.document.select_only(block);
        app.saved = app.document.snapshot();
        app.status = "Bereit. Mit Umschalt-Klick mehrere Körper wählen.".to_owned();
        app
    }

    fn add_primitive(&mut self, primitive: Primitive) {
        let name = primitive.label();
        let mesh = match primitive {
            Primitive::Cube => gb_kernel::cube(DVec3::splat(40.0)),
            Primitive::Cylinder => gb_kernel::cylinder(7.0, 60.0, 96),
            Primitive::Sphere => gb_kernel::sphere(20.0, 64, 32),
            Primitive::Cone => gb_kernel::cone(18.0, 0.0, 45.0, 64),
            Primitive::Torus => gb_kernel::torus(24.0, 8.0, 96, 48),
            Primitive::Pyramid => gb_kernel::pyramid(40.0, 45.0),
            Primitive::Wedge => gb_kernel::wedge(DVec3::new(40.0, 30.0, 25.0)),
            Primitive::Hexagon => gb_kernel::hexagon(20.0, 40.0),
            Primitive::Tetrahedron => gb_kernel::tetrahedron(45.0),
        };

        self.document
            .edit(format!("{name} hinzufügen"), |document| {
                let id = document.add(standing(Body::new(name, mesh)));
                document.select_only(id);
            });
        self.meshes_dirty = true;
        self.instances_dirty = true;
        self.status = format!("{name} hinzugefügt");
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
        self.offer_repair();
    }

    /// Uploads geometry and instance data that changed since the last frame.
    fn sync_gpu(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let Self {
            renderer,
            handles,
            document,
            meshes_dirty,
            instances_dirty,
            smooth_shading,
            ..
        } = self;

        let Some(scene) = renderer.as_mut() else {
            return;
        };

        scene.settings_mut().smooth = *smooth_shading;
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
                        [0.36, 0.62, 0.95]
                    } else {
                        body.color
                    },
                })
                .collect();
            scene.set_instances(device, queue, &instances);
            *instances_dirty = false;
        }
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
}

impl Mr3d {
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

    /// Inserts copies of `bodies`, offset so they are visible, as one step.
    fn insert_copies(&mut self, step: &str, bodies: &[Body]) {
        self.document.edit(step, |document| {
            for id in document.paste(bodies) {
                if let Some(body) = document.get_mut(id) {
                    body.transform =
                        DMat4::from_translation(DVec3::X * COPY_OFFSET_MM) * body.transform;
                }
            }
        });
        self.meshes_dirty = true;
        self.instances_dirty = true;
        self.status = format!("{step}: {} Objekt(e)", bodies.len());
    }

    fn selected_copies(&self) -> Vec<Body> {
        self.document
            .selected_bodies()
            .into_iter()
            .cloned()
            .collect()
    }

    fn duplicate_selected(&mut self) {
        let bodies = self.selected_copies();
        if !bodies.is_empty() {
            self.insert_copies("Duplizieren", &bodies);
        }
    }

    fn copy_selected(&mut self, context: &egui::Context) {
        let bodies = self.selected_copies();
        if bodies.is_empty() {
            return;
        }
        // The system only reports "paste" when its clipboard holds something.
        context.copy_text(format!("Mr.3D: {} Objekt(e)", bodies.len()));
        self.status = format!("Kopiert: {} Objekt(e)", bodies.len());
        self.clipboard = bodies;
    }

    fn cut_selected(&mut self, context: &egui::Context) {
        if self.document.selection().is_empty() {
            return;
        }
        self.copy_selected(context);
        self.delete_selected();
    }

    fn paste_clipboard(&mut self) {
        if !self.clipboard.is_empty() {
            let bodies = self.clipboard.clone();
            self.insert_copies("Einfügen", &bodies);
            // A second paste lands beside the first one, not inside it.
            self.clipboard = self.selected_copies();
        }
    }

    fn shortcuts(&mut self, context: &egui::Context) {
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

        // The system turns Ctrl/Cmd+C, X and V into these events. A text field
        // in use keeps them for itself, as it does with Ctrl/Cmd+A.
        if !context.egui_wants_keyboard_input() {
            for event in context.input(|input| input.events.clone()) {
                match event {
                    egui::Event::Copy => self.copy_selected(context),
                    egui::Event::Cut => self.cut_selected(context),
                    egui::Event::Paste(_) => self.paste_clipboard(),
                    _ => {}
                }
            }
            if context.input_mut(|input| input.consume_key(command, egui::Key::A)) {
                self.document.select_all();
                self.instances_dirty = true;
            }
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
            // Escape leaves the measuring tool before it drops the selection.
            if self.measure.take().is_none()
                && self.tool.take().is_none()
                && self.stamp.take().is_none()
            {
                self.document.clear_selection();
                self.instances_dirty = true;
            }
        }
    }

    fn settle_selected(&mut self) {
        self.document.edit("Auf den Boden setzen", |document| {
            document.settle_selection()
        });
        self.instances_dirty = true;
        self.status = "Auf den Boden gesetzt".to_owned();
    }

    fn mirror_selected(&mut self, axis: usize) {
        self.document
            .edit("Spiegeln", |document| document.mirror_selection(axis));
        self.meshes_dirty = true;
        self.instances_dirty = true;
        self.status = "Gespiegelt".to_owned();
    }

    fn group_selected(&mut self) {
        self.document
            .edit("Gruppieren", |document| document.group_selection());
        self.status = "Gruppiert".to_owned();
    }

    fn ungroup_selected(&mut self) {
        self.document.edit("Gruppierung aufheben", |document| {
            document.ungroup_selection()
        });
        self.status = "Gruppierung aufgehoben".to_owned();
    }
}

impl eframe::App for Mr3d {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let Some(render_state) = frame.wgpu_render_state() else {
            return;
        };
        let device = render_state.device.clone();
        let queue = render_state.queue.clone();
        let context = ui.ctx().clone();

        if self.job.is_none() {
            self.shortcuts(&context);
        }

        let colors = style::palette(context.theme());
        let frame = egui::Frame::new()
            .fill(colors.surface)
            .inner_margin(egui::Margin::symmetric(10, 6));
        egui::Panel::top("header")
            .frame(frame)
            .show(ui, |ui| self.header(ui));
        egui::Panel::bottom("status")
            .frame(frame)
            .show(ui, |ui| self.status_line(ui));
        egui::Panel::right("objects")
            .frame(frame)
            .resizable(false)
            .exact_size(OBJECT_LIST_WIDTH)
            .show(ui, |ui| self.object_list(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let available = ui.available_size();
                let pixels_per_point = context.pixels_per_point();
                // The render target must match the rect the texture is painted
                // into, otherwise the projection is stretched horizontally.
                let width = ((available.x * pixels_per_point) as u32).max(1);
                let height = ((available.y * pixels_per_point) as u32).max(1);

                let (rect, response) =
                    ui.allocate_exact_size(available, egui::Sense::click_and_drag());

                // While measuring, dragging only turns the view.
                let dragging = if self.stamp.is_some() {
                    let free = !context.input(|input| input.modifiers.alt);
                    self.stamp_interaction(rect, &response, free)
                } else {
                    self.measure.is_none()
                        && self.drag_interaction(rect, &response, &device, &queue)
                };

                // Orbiting is suppressed while a body or a handle is being
                // dragged, otherwise the same gesture would move the camera too.
                if !dragging && response.dragged_by(egui::PointerButton::Primary) {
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
                if self.job.is_none() {
                    for path in dropped {
                        self.import(&path);
                    }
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
                    let settings = scene.settings_mut();
                    settings.background = colors.viewport;
                    settings.grid_color = colors.grid;
                    settings.show_grid = self.show_grid;
                    settings.display = self.display;
                    settings.floor = colors.floor;
                    settings.shadows = self.shadows;
                    settings.reflections = self.reflections;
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
                }

                if self.measure.is_none() && self.stamp.is_none() {
                    self.paint_handles(ui, rect);
                }
                self.paint_stamp(ui, rect);
                self.paint_measure(ui, rect);
                self.paint_tool_plane(ui, rect);

                if self.measure.is_some() {
                    if response.clicked()
                        && let Some(pointer) = response.interact_pointer_pos()
                    {
                        self.measure_click(rect, pointer);
                    }
                } else if self.stamp.is_some() {
                    // Handled above, together with dragging.
                } else if response.clicked() {
                    let shift = context.input(|input| input.modifiers.shift);
                    let picked = response
                        .interact_pointer_pos()
                        .and_then(|pointer| self.pick_body(rect, pointer, &device, &queue));

                    match picked {
                        Some(id) => self.document.click(id, shift || self.multi_select),
                        None => self.document.clear_selection(),
                    }
                    self.instances_dirty = true;
                }

                if self.measure.is_none() && self.stamp.is_none() {
                    self.transform_bar(&context, rect);
                }
                context.request_repaint();
            });

        self.model_info(&context);
        self.tool_windows(&context);
        self.stamp_windows(&context);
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

#[cfg(test)]
mod tests {
    /// A broken file would silently leave Windows without an icon.
    #[test]
    fn the_built_in_icon_can_be_read() {
        let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
            .expect("the icon is a PNG");
        assert_eq!((icon.width, icon.height), (256, 256));
    }
}
