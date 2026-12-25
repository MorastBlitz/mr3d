//! Everything the mouse drags in the viewport: bodies across the ground, the
//! arrows, rings and scale handles of the current mode, and the frame corners.
//!
//! Every drag is one matrix applied to the start transforms of the selection,
//! and one undo step.

use eframe::{egui, wgpu};
use gb_core::{Aabb, DMat3, DMat4, DQuat, DVec3, EntityId};
use gb_doc::snap::{Face, flat_faces, snap};

use super::chrome::Mode;
use super::gizmo::{self, Axis, ScreenGizmo};
use super::{SolidBuilder, style};

/// Grid for moving, in millimetres.
const MOVE_STEP: f64 = 1.0;
/// Grid for turning, in degrees.
const TURN_STEP: f64 = 1.0;
/// Grid for scaling.
const SCALE_STEP: f64 = 0.01;
const MIN_SCALE: f64 = 0.01;
/// How close to a handle, in points, still counts as grabbing it.
const SLACK: f32 = 10.0;
const HANDLE_SIZE: f32 = 7.0;
/// Snapping compares every face with every other one; only the biggest matter.
const MAX_FACES: usize = 200;

enum Kind {
    Ground {
        grab: DVec3,
    },
    Arrow {
        axis: Axis,
        direction: egui::Vec2,
        points_per_mm: f32,
    },
    Ring {
        axis: Axis,
        centre: egui::Pos2,
        toward_viewer: bool,
    },
    /// Along one of the body's own axes.
    Stretch {
        axis: Axis,
        rotation: DQuat,
        origin: egui::Pos2,
        tip: egui::Pos2,
    },
    Corner {
        centre: egui::Pos2,
    },
}

pub(super) struct Drag {
    kind: Kind,
    bases: Vec<(EntityId, DMat4)>,
    /// Centre of the selection when the drag began.
    pivot: DVec3,
    start: egui::Pos2,
    /// Flat faces of the dragged and of the resting bodies, for snapping.
    moving: Vec<Face>,
    fixed: Vec<Face>,
}

impl Drag {
    fn label(&self) -> &'static str {
        match self.kind {
            Kind::Ground { .. } | Kind::Arrow { .. } => "Verschieben",
            Kind::Ring { .. } => "Drehen",
            Kind::Stretch { .. } | Kind::Corner { .. } => "Skalieren",
        }
    }
}

/// Uniform or per-axis scaling about a point, along axes turned by `rotation`.
fn scale_about(pivot: DVec3, rotation: DQuat, factors: DVec3) -> DMat4 {
    let turned = DMat3::from_quat(rotation);
    let linear = turned * DMat3::from_diagonal(factors) * turned.transpose();
    DMat4::from_translation(pivot) * DMat4::from_mat3(linear) * DMat4::from_translation(-pivot)
}

fn largest_faces(mut faces: Vec<Face>) -> Vec<Face> {
    faces.sort_by_key(|face| std::cmp::Reverse(face.points.len()));
    faces.truncate(MAX_FACES);
    faces
}

impl SolidBuilder {
    fn selection_bounds(&self) -> Option<Aabb> {
        self.document
            .selected_bodies()
            .iter()
            .map(|body| body.bounds())
            .filter(|bounds| !bounds.is_empty())
            .reduce(Aabb::union)
    }

    /// The first selected body's rotation.
    fn selection_rotation(&self) -> DQuat {
        let Some(body) = self
            .document
            .selection()
            .first()
            .and_then(|id| self.document.get(*id))
        else {
            return DQuat::IDENTITY;
        };
        let degrees = body.placement().rotation_degrees;
        DQuat::from_euler(
            gb_core::EulerRot::XYZ,
            degrees.x.to_radians(),
            degrees.y.to_radians(),
            degrees.z.to_radians(),
        )
    }

    /// Arrows for moving, or the handles along the body's axes for scaling.
    /// Scaling single axes is only offered for one body: several bodies turned
    /// differently have no common axes without shearing them.
    fn axis_handles(&self, rect: egui::Rect) -> Option<ScreenGizmo> {
        let pivot = self.selection_bounds()?.center();
        match self.mode {
            Mode::Move => ScreenGizmo::project(&self.camera, rect, pivot),
            Mode::Scale if self.document.selection().len() == 1 => {
                let rotation = self.selection_rotation();
                let axes = Axis::ALL.map(|axis| rotation * axis.unit());
                ScreenGizmo::project_axes(&self.camera, rect, pivot, axes)
            }
            Mode::Scale | Mode::Rotate => None,
        }
    }

    /// The selection box on screen; its corners scale uniformly.
    fn selection_frame(&self, rect: egui::Rect) -> Option<egui::Rect> {
        self.document
            .selected_bodies()
            .iter()
            .filter_map(|body| gizmo::bounds_rect(&self.camera, rect, &body.bounds()))
            .reduce(egui::Rect::union)
            .map(|frame| frame.expand(3.0))
    }

    /// Which handle sits under the pointer.
    fn handle_at(&self, rect: egui::Rect, pointer: egui::Pos2) -> Option<Kind> {
        if let Some(frame) = self.selection_frame(rect)
            && gizmo::corner_hit(frame, pointer, SLACK).is_some()
        {
            return Some(Kind::Corner {
                centre: frame.center(),
            });
        }

        if let Some(handles) = self.axis_handles(rect)
            && let Some(axis) = handles.hit(pointer, SLACK)
        {
            return match self.mode {
                Mode::Move => handles.direction(axis).map(|direction| Kind::Arrow {
                    axis,
                    direction,
                    points_per_mm: handles.points_per_mm[axis.index()],
                }),
                _ => Some(Kind::Stretch {
                    axis,
                    rotation: self.selection_rotation(),
                    origin: handles.origin,
                    tip: handles.tips[axis.index()],
                }),
            };
        }

        if self.mode == Mode::Rotate {
            let pivot = self.selection_bounds()?.center();
            let (_, axis) = Axis::ALL
                .iter()
                .filter_map(|&axis| {
                    let ring = gizmo::ring(&self.camera, rect, pivot, axis)?;
                    Some((gizmo::ring_distance(&ring, pointer), axis))
                })
                .filter(|(distance, _)| *distance <= SLACK)
                .min_by(|a, b| a.0.total_cmp(&b.0))?;
            let centre = gizmo::screen_point(&self.camera, rect, pivot)?;
            let eye = self.camera.eye().as_dvec3();
            return Some(Kind::Ring {
                axis,
                centre,
                toward_viewer: axis.unit().dot(eye - pivot) >= 0.0,
            });
        }
        None
    }

    fn begin_drag(
        &mut self,
        rect: egui::Rect,
        pointer: egui::Pos2,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        let kind = match self.handle_at(rect, pointer) {
            Some(kind) => kind,
            None => {
                // A drag starting on a body moves it; elsewhere it is the
                // camera's.
                let Some(id) = self.pick_body(rect, pointer, device, queue) else {
                    return;
                };
                let Some(grab) = gizmo::ground_point(&self.camera, rect, pointer) else {
                    return;
                };
                if !self.document.is_selected(id) {
                    self.document.click(id, self.multi_select);
                    self.instances_dirty = true;
                }
                Kind::Ground { grab }
            }
        };
        let Some(bounds) = self.selection_bounds() else {
            return;
        };

        let bases = self
            .document
            .selected_bodies()
            .iter()
            .map(|body| (body.id, body.transform))
            .collect();

        let mut moving = Vec::new();
        let mut fixed = Vec::new();
        if matches!(kind, Kind::Ground { .. } | Kind::Arrow { .. }) {
            for body in self.document.bodies() {
                let faces = flat_faces(&body.world_mesh());
                if self.document.is_selected(body.id) {
                    moving.extend(faces);
                } else {
                    fixed.extend(faces);
                }
            }
        }

        self.drag_snapshot = Some(self.document.snapshot());
        self.drag = Some(Drag {
            kind,
            bases,
            pivot: bounds.center(),
            start: pointer,
            moving: largest_faces(moving),
            fixed: largest_faces(fixed),
        });
    }

    fn update_drag(&mut self, rect: egui::Rect, pointer: egui::Pos2, free: bool) {
        let Some(drag) = self.drag.as_ref() else {
            return;
        };
        let pivot = drag.pivot;
        let mut change = match &drag.kind {
            Kind::Ground { grab } => {
                let Some(current) = gizmo::ground_point(&self.camera, rect, pointer) else {
                    return;
                };
                // Only across the ground; a body keeps its height.
                let mut offset = current - *grab;
                offset.z = 0.0;
                DMat4::from_translation(gizmo::snap_vector(offset, MOVE_STEP))
            }
            Kind::Arrow {
                axis,
                direction,
                points_per_mm,
            } => {
                let millimetres =
                    gizmo::drag_millimetres(drag.start, pointer, *direction, *points_per_mm);
                DMat4::from_translation(gizmo::snapped_translation(
                    DVec3::ZERO,
                    *axis,
                    millimetres,
                    MOVE_STEP,
                ))
            }
            Kind::Ring {
                axis,
                centre,
                toward_viewer,
            } => {
                let degrees = gizmo::rotation_degrees(*centre, drag.start, pointer, *toward_viewer);
                let degrees = (degrees / TURN_STEP).round() * TURN_STEP;
                let rotation = DQuat::from_axis_angle(axis.unit(), degrees.to_radians());
                DMat4::from_translation(pivot)
                    * DMat4::from_quat(rotation)
                    * DMat4::from_translation(-pivot)
            }
            Kind::Stretch {
                axis,
                rotation,
                origin,
                tip,
            } => {
                let factor = gizmo::snap_scale(
                    gizmo::axis_factor(*origin, *tip, drag.start, pointer),
                    SCALE_STEP,
                    MIN_SCALE,
                );
                let mut factors = DVec3::ONE;
                factors[axis.index()] = factor;
                scale_about(pivot, *rotation, factors)
            }
            Kind::Corner { centre } => {
                let factor = gizmo::snap_scale(
                    gizmo::scale_factor(drag.start, pointer, *centre),
                    SCALE_STEP,
                    MIN_SCALE,
                );
                scale_about(pivot, DQuat::IDENTITY, DVec3::splat(factor))
            }
        };

        if self.snapping && !free && !drag.fixed.is_empty() {
            let moved: Vec<Face> = drag
                .moving
                .iter()
                .map(|face| face.transformed(change))
                .collect();
            if let Some(adjustment) = snap(&moved, &drag.fixed) {
                change = adjustment * change;
            }
        }

        for (id, base) in &drag.bases {
            if let Some(body) = self.document.get_mut(*id) {
                body.transform = change * *base;
            }
        }
        self.instances_dirty = true;
    }

    /// Runs the drags of this frame. `true` while one is active, so the camera
    /// must keep still.
    pub(super) fn drag_interaction(
        &mut self,
        rect: egui::Rect,
        response: &egui::Response,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> bool {
        if response.drag_started_by(egui::PointerButton::Primary)
            // Where the button went down, not where the drag was recognised.
            && let Some(pointer) = response.ctx.input(|input| input.pointer.press_origin())
        {
            self.begin_drag(rect, pointer, device, queue);
        }
        if response.dragged_by(egui::PointerButton::Primary)
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let free = response.ctx.input(|input| input.modifiers.alt);
            self.update_drag(rect, pointer, free);
        }
        let active = self.drag.is_some();
        if response.drag_stopped()
            && let Some(drag) = self.drag.take()
            && let Some(before) = self.drag_snapshot.take()
        {
            self.document.commit(drag.label(), before);
        }
        active
    }

    /// Draws the selection box and the handles of the current mode.
    pub(super) fn paint_handles(&self, ui: &egui::Ui, rect: egui::Rect) {
        let painter = ui.painter().with_clip_rect(rect);

        if let Some(frame) = self.selection_frame(rect) {
            painter.rect_stroke(
                frame,
                egui::CornerRadius::same(3),
                egui::Stroke::new(1.5, style::ACCENT),
                egui::StrokeKind::Middle,
            );
            for corner in gizmo::corners(frame) {
                let handle = egui::Rect::from_center_size(corner, egui::Vec2::splat(HANDLE_SIZE));
                painter.rect_filled(handle, egui::CornerRadius::same(2), style::ACCENT);
            }
        }

        if let Some(handles) = self.axis_handles(rect) {
            for axis in Axis::ALL {
                let tip = handles.tips[axis.index()];
                painter.line_segment([handles.origin, tip], egui::Stroke::new(2.5, axis.color()));
                if self.mode == Mode::Scale {
                    let knob = egui::Rect::from_center_size(tip, egui::Vec2::splat(9.0));
                    painter.rect_filled(knob, egui::CornerRadius::ZERO, axis.color());
                } else {
                    painter.circle_filled(tip, 5.0, axis.color());
                }
                painter.text(
                    tip + egui::vec2(8.0, -8.0),
                    egui::Align2::LEFT_BOTTOM,
                    axis.label(),
                    egui::FontId::proportional(12.0),
                    axis.color(),
                );
            }
            painter.circle_filled(handles.origin, 3.0, egui::Color32::from_gray(220));
        }

        if self.mode == Mode::Rotate
            && let Some(bounds) = self.selection_bounds()
        {
            for axis in Axis::ALL {
                if let Some(ring) = gizmo::ring(&self.camera, rect, bounds.center(), axis) {
                    painter.add(egui::Shape::closed_line(
                        ring,
                        egui::Stroke::new(2.5, axis.color()),
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretching_a_turned_body_along_its_own_axis_does_not_shear() {
        let rotation = DQuat::from_rotation_z(0.6);
        let base =
            DMat4::from_scale_rotation_translation(DVec3::ONE, rotation, DVec3::new(5.0, 0.0, 0.0));
        let change = scale_about(
            DVec3::new(5.0, 0.0, 0.0),
            rotation,
            DVec3::new(3.0, 1.0, 1.0),
        );
        let result = change * base;

        let x = result.x_axis.truncate();
        let y = result.y_axis.truncate();
        assert!((x.length() - 3.0).abs() < 1e-9);
        assert!((y.length() - 1.0).abs() < 1e-9);
        assert!(x.dot(y).abs() < 1e-9);
        assert!((result.w_axis.truncate() - DVec3::new(5.0, 0.0, 0.0)).length() < 1e-9);
    }
}
