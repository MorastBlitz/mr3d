//! The editing tools: their settings window, the plane preview, and running
//! the computation beside the interface.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui;
use gb_core::{
    Aabb, CancelToken, DQuat, DVec3, EntityId, GbError, Mesh, NoProgress, Progress, Unit,
};
use gb_doc::Snapshot;
use gb_kernel::Operation;

use super::{SolidBuilder, gizmo, style, unit_label};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Both,
    Top,
    Bottom,
}

/// A tool whose settings window is open.
#[derive(Clone, Copy, Debug)]
pub enum Tool {
    Split {
        /// Degrees about X and Y; both zero is a level cut.
        tilt: [f64; 2],
        /// Distance of the plane from the middle of the selection.
        position: f64,
        keep: Keep,
    },
    Simplify {
        /// 1 to 100.
        level: f64,
    },
    Smooth {
        /// 0 to 100.
        strength: f64,
        keep_edges: bool,
    },
    Hollow {
        wall: f64,
    },
    Extrude {
        /// Above the ground, in millimetres.
        height: f64,
    },
}

impl Tool {
    fn title(&self) -> &'static str {
        match self {
            Self::Split { .. } => "Aufteilen",
            Self::Simplify { .. } => "Vereinfachen",
            Self::Smooth { .. } => "Glätten",
            Self::Hollow { .. } => "Aushöhlen",
            Self::Extrude { .. } => "Extrudieren",
        }
    }
}

/// New geometry for some bodies: several meshes add bodies, none removes one.
type Changes = Vec<(EntityId, Vec<Mesh>)>;

pub(super) struct Job {
    step: &'static str,
    result: Receiver<Result<Changes, String>>,
    cancel: CancelToken,
    /// The scene the input was taken from.
    taken: Snapshot,
}

/// What went wrong, in words for the status line.
pub(super) fn explain(step: &str, error: GbError) -> String {
    let reason = match error {
        GbError::NotWatertight { .. } => "ein Objekt ist nicht geschlossen, bitte erst reparieren",
        GbError::OperationFailed(_) if step == "Prägen" => {
            "das Muster ragt über das Objekt hinaus, bitte verschieben oder verkleinern"
        }
        GbError::OperationFailed(_) if step == "Aushöhlen" => {
            "das Objekt ist für diese Wandstärke zu dünn"
        }
        GbError::OperationFailed(_) if step == "Extrudieren" => {
            "das Objekt liegt unter der Grundfläche"
        }
        other => return format!("{step} fehlgeschlagen: {other}"),
    };
    format!("{step} nicht möglich: {reason}")
}

/// The split plane: unit normal and its offset along it.
fn split_plane(bounds: Aabb, tilt: [f64; 2], position: f64) -> (DVec3, f64) {
    let normal = DQuat::from_rotation_x(tilt[0].to_radians())
        * DQuat::from_rotation_y(tilt[1].to_radians())
        * DVec3::Z;
    (normal, normal.dot(bounds.center()) + position)
}

/// Applies `tool` to one body.
fn run(tool: Tool, bounds: Aabb, mesh: &Mesh, progress: &Progress) -> gb_core::Result<Vec<Mesh>> {
    Ok(match tool {
        Tool::Split {
            tilt,
            position,
            keep,
        } => {
            let (normal, offset) = split_plane(bounds, tilt, position);
            let (above, below) = gb_kernel::split(mesh, normal, offset)?;
            match keep {
                Keep::Both => vec![above, below],
                Keep::Top => vec![above],
                Keep::Bottom => vec![below],
            }
        }
        Tool::Simplify { level } => {
            // Level 100 lets the surface move by 2 % of the body's size.
            let tolerance = mesh.bounds().size().length() * level / 100.0 * 0.02;
            vec![gb_kernel::simplify(mesh, tolerance)?]
        }
        Tool::Smooth {
            strength,
            keep_edges,
        } => vec![gb_kernel::smooth(mesh, strength / 100.0, keep_edges)?],
        Tool::Hollow { wall } => vec![gb_kernel::hollow(mesh, wall, progress)?],
        Tool::Extrude { height } => vec![gb_kernel::extrude_down(mesh, height)?],
    })
}

/// A drag field for a length stored in millimetres and shown in `unit`.
pub(super) fn length_field(ui: &mut egui::Ui, millimetres: &mut f64, unit: Unit) {
    let mut shown = unit.from_mm(*millimetres);
    let field = egui::DragValue::new(&mut shown)
        .speed(unit.from_mm(0.2))
        .max_decimals(3)
        .suffix(format!(" {}", unit_label(unit)));
    if ui.add(field).changed() {
        *millimetres = unit.to_mm(shown);
    }
}

impl SolidBuilder {
    fn selected_bounds(&self) -> Option<Aabb> {
        self.document
            .selected_bodies()
            .iter()
            .map(|body| body.bounds())
            .filter(|bounds| !bounds.is_empty())
            .reduce(Aabb::union)
    }

    /// Opens a tool's window with sensible values for the selection.
    pub(super) fn open_tool(&mut self, mut tool: Tool) {
        if let (Tool::Extrude { height }, Some(bounds)) = (&mut tool, self.selected_bounds()) {
            *height = (bounds.min.z + bounds.size().z * 0.1).max(0.1);
        }
        self.measure = None;
        self.stamp = None;
        self.tool = Some(tool);
    }

    /// Runs `work` on its own thread; the window shows that it is busy.
    pub(super) fn start(
        &mut self,
        context: &egui::Context,
        step: &'static str,
        work: impl FnOnce(&Progress) -> Result<Changes, String> + Send + 'static,
    ) {
        let cancel = CancelToken::new();
        let progress = Progress::new(cancel.clone(), Arc::new(NoProgress));
        let (sender, result) = channel();
        let context = context.clone();
        std::thread::spawn(move || {
            // Nobody listens after "cancel", which is fine.
            let _ = sender.send(work(&progress));
            context.request_repaint();
        });
        self.job = Some(Job {
            step,
            result,
            cancel,
            taken: self.document.snapshot(),
        });
    }

    /// Union, intersection or subtraction of all selected bodies. The result
    /// takes the place of the one selected first.
    pub(super) fn combine_selected(&mut self, context: &egui::Context, operation: Operation) {
        let step = match operation {
            Operation::Union => "Zusammenführen",
            Operation::Intersection => "Überschneiden",
            Operation::Difference => "Subtrahieren",
        };
        let targets: Vec<(EntityId, Mesh)> = self
            .document
            .selected_bodies()
            .iter()
            .map(|body| (body.id, body.world_mesh()))
            .collect();
        // Selection order decides what the others are subtracted from.
        let ordered: Vec<(EntityId, Mesh)> = self
            .document
            .selection()
            .iter()
            .filter_map(|id| targets.iter().find(|(found, _)| found == id).cloned())
            .collect();
        if ordered.len() < 2 {
            return;
        }
        self.start(context, step, move |progress| {
            let meshes: Vec<Mesh> = ordered.iter().map(|(_, mesh)| mesh.clone()).collect();
            let result = gb_kernel::combine(operation, &meshes, progress)
                .map_err(|error| explain(step, error))?;
            if result.is_empty() {
                return Err(format!("{step}: Es bliebe nichts übrig"));
            }
            let mut changes: Changes = ordered.iter().map(|(id, _)| (*id, Vec::new())).collect();
            changes[0].1 = vec![result];
            Ok(changes)
        });
    }

    fn apply_tool(&mut self, context: &egui::Context, tool: Tool) {
        let Some(bounds) = self.selected_bounds() else {
            return;
        };
        let step = tool.title();
        let targets: Vec<(EntityId, Mesh)> = self
            .document
            .selected_bodies()
            .iter()
            .map(|body| (body.id, body.world_mesh()))
            .collect();
        self.start(context, step, move |progress| {
            targets
                .iter()
                .map(|(id, mesh)| {
                    let meshes =
                        run(tool, bounds, mesh, progress).map_err(|error| explain(step, error))?;
                    Ok((*id, meshes))
                })
                .collect()
        });
    }

    /// Takes over a finished computation.
    fn poll_job(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        let outcome = match job.result.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(format!("{} abgebrochen", job.step)),
            Ok(outcome) => outcome,
        };
        let Some(job) = self.job.take() else {
            return;
        };
        match outcome {
            Err(message) => self.status = message,
            Ok(_) if !job.taken.same_content(&self.document.snapshot()) => {
                self.status = format!(
                    "{} verworfen: Die Szene wurde inzwischen geändert",
                    job.step
                );
            }
            Ok(changes) => {
                self.document.edit(job.step, |document| {
                    let mut selection = Vec::new();
                    for (id, meshes) in changes {
                        selection.extend(document.replace(id, meshes));
                    }
                    document.set_selection(selection);
                });
                self.tool = None;
                self.stamp = None;
                self.meshes_dirty = true;
                self.instances_dirty = true;
                self.status = format!("{} fertig", job.step);
            }
        }
    }

    /// The settings window of the open tool, or the busy window.
    pub(super) fn tool_windows(&mut self, context: &egui::Context) {
        self.poll_job();
        if let Some(job) = &self.job {
            let mut cancelled = false;
            egui::Modal::new(egui::Id::unique("busy")).show(context, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("{} …", job.step));
                });
                cancelled = ui.button("Abbrechen").clicked();
            });
            if cancelled {
                job.cancel.cancel();
                self.status = format!("{} abgebrochen", job.step);
                self.job = None;
            }
            return;
        }

        let Some(mut tool) = self.tool else {
            return;
        };
        if self.document.selection().is_empty() {
            self.tool = None;
            return;
        }
        let unit = self.unit;
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new(tool.title())
            .id(egui::Id::unique("tool"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(14.0, 140.0))
            .show(context, |ui| {
                egui::Grid::new("tool-values")
                    .num_columns(2)
                    .show(ui, |ui| match &mut tool {
                        Tool::Split {
                            tilt,
                            position,
                            keep,
                        } => {
                            ui.label("Abstand zur Mitte");
                            length_field(ui, position, unit);
                            ui.end_row();
                            for (label, angle) in ["Neigung um X", "Neigung um Y"]
                                .into_iter()
                                .zip(tilt.iter_mut())
                            {
                                ui.label(label);
                                ui.add(egui::DragValue::new(angle).suffix("°"));
                                ui.end_row();
                            }
                            ui.label("Behalten");
                            ui.horizontal(|ui| {
                                ui.selectable_value(keep, Keep::Both, "Beide");
                                ui.selectable_value(keep, Keep::Top, "Oben");
                                ui.selectable_value(keep, Keep::Bottom, "Unten");
                            });
                            ui.end_row();
                        }
                        Tool::Simplify { level } => {
                            ui.label("Stufe");
                            ui.add(egui::Slider::new(level, 1.0..=100.0).integer());
                            ui.end_row();
                        }
                        Tool::Smooth {
                            strength,
                            keep_edges,
                        } => {
                            ui.label("Stärke");
                            ui.add(egui::Slider::new(strength, 0.0..=100.0).integer());
                            ui.end_row();
                            ui.label("Kanten");
                            ui.checkbox(keep_edges, "scharf lassen");
                            ui.end_row();
                        }
                        Tool::Hollow { wall } => {
                            ui.label("Wandstärke mindestens");
                            length_field(ui, wall, unit);
                            *wall = wall.max(0.1);
                            ui.end_row();
                        }
                        Tool::Extrude { height } => {
                            ui.label("Ab Höhe");
                            length_field(ui, height, unit);
                            *height = height.max(0.0);
                            ui.end_row();
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    apply = ui.button("Anwenden").clicked();
                    cancel = ui.button("Abbrechen").clicked();
                });
            });

        self.tool = (open && !cancel).then_some(tool);
        if apply {
            self.apply_tool(context, tool);
        }
    }

    /// Shows where the cut of the open tool would run.
    pub(super) fn paint_tool_plane(&self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(bounds) = self.selected_bounds() else {
            return;
        };
        let (normal, centre) = match self.tool {
            Some(Tool::Split { tilt, position, .. }) => {
                let (normal, _) = split_plane(bounds, tilt, position);
                (normal, bounds.center() + normal * position)
            }
            Some(Tool::Extrude { height }) => {
                let middle = bounds.center();
                (DVec3::Z, DVec3::new(middle.x, middle.y, height))
            }
            _ => return,
        };
        let side = normal.any_orthonormal_vector();
        let other = normal.cross(side);
        let reach = bounds.size().length() * 0.6;
        let corners: Option<Vec<egui::Pos2>> = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
            .into_iter()
            .map(|(a, b)| {
                let corner = centre + (side * a + other * b) * reach;
                gizmo::screen_point(&self.camera, rect, corner)
            })
            .collect();
        if let Some(corners) = corners {
            ui.painter()
                .with_clip_rect(rect)
                .add(egui::Shape::convex_polygon(
                    corners,
                    style::ACCENT.gamma_multiply(0.25),
                    egui::Stroke::new(1.5, style::ACCENT),
                ));
        }
    }

    /// Offers to repair bodies that came in with holes or turned faces.
    pub(super) fn offer_repair(&mut self) {
        let broken: Vec<EntityId> = self
            .document
            .bodies()
            .iter()
            .filter(|body| !body.mesh.is_watertight())
            .map(|body| body.id)
            .collect();
        if broken.is_empty() {
            return;
        }
        let answer = rfd::MessageDialog::new()
            .set_title(super::strings::TITLE)
            .set_description(format!(
                "{} Objekt(e) sind nicht geschlossen. Jetzt reparieren?",
                broken.len()
            ))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if answer == rfd::MessageDialogResult::Yes {
            self.document.set_selection(broken);
            self.repair_selected();
        }
    }
}
