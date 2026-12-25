//! The measuring tool: two clicks on the model, the distance between them.

use eframe::egui;
use gb_core::{DVec3, Mesh};
use gb_doc::Snapshot;

use super::{SolidBuilder, gizmo, style};

/// How far, in points on screen, a click may jump to a corner or edge.
const REACH_POINTS: f64 = 10.0;

pub(super) struct Measure {
    points: Vec<DVec3>,
    /// The scene the points were taken on; after any change they are stale.
    taken: Snapshot,
}

impl SolidBuilder {
    pub(super) fn toggle_measure(&mut self) {
        self.measure = match self.measure {
            Some(_) => None,
            None => {
                self.tool = None;
                self.stamp = None;
                self.status = "Messen: zwei Punkte anklicken, Esc beendet".to_owned();
                Some(Measure {
                    points: Vec::new(),
                    taken: self.document.snapshot(),
                })
            }
        };
    }

    pub(super) fn measure_click(&mut self, rect: egui::Rect, pointer: egui::Pos2) {
        let Some((origin, direction)) = gizmo::ray(&self.camera, rect, pointer) else {
            return;
        };
        let meshes: Vec<Mesh> = self
            .document
            .bodies()
            .iter()
            .map(|body| body.world_mesh())
            .collect();
        // Millimetres that one point on screen covers, per millimetre of depth.
        let spread = 2.0 * f64::from((self.camera.fov_y_radians * 0.5).tan())
            / f64::from(rect.height().max(1.0));
        let eye = self.camera.eye().as_dvec3();
        let Some(point) = gb_doc::measure::pick_point(&meshes, origin, direction, |point| {
            REACH_POINTS * spread * point.distance(eye)
        }) else {
            return;
        };
        if let Some(measure) = &mut self.measure {
            // A third click starts over.
            if measure.points.len() >= 2 {
                measure.points.clear();
            }
            measure.points.push(point);
        }
    }

    pub(super) fn paint_measure(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(measure) = &mut self.measure else {
            return;
        };
        let now = self.document.snapshot();
        if !now.same_content(&measure.taken) {
            measure.points.clear();
            measure.taken = now;
        }

        let painter = ui.painter().with_clip_rect(rect);
        let on_screen: Vec<egui::Pos2> = measure
            .points
            .iter()
            .filter_map(|point| gizmo::screen_point(&self.camera, rect, *point))
            .collect();
        if let [from, to] = on_screen[..] {
            painter.line_segment([from, to], egui::Stroke::new(2.0, style::ACCENT));
        }
        for point in &on_screen {
            painter.circle_filled(*point, 4.5, style::ACCENT);
        }

        if let [from, to] = measure.points[..] {
            let unit = self.unit;
            let show = |millimetres: f64| format!("{:.2}", unit.from_mm(millimetres));
            let delta = (to - from).abs();
            let text = format!(
                "{} {}\nX {}   Y {}   Z {}",
                show(from.distance(to)),
                super::unit_label(unit),
                show(delta.x),
                show(delta.y),
                show(delta.z),
            );
            let visuals = ui.visuals();
            let galley = painter.layout_no_wrap(
                text,
                egui::FontId::proportional(14.0),
                visuals.text_color(),
            );
            let area = egui::Rect::from_min_size(
                rect.center_top() + egui::vec2(-galley.size().x / 2.0, 14.0),
                galley.size(),
            );
            painter.rect_filled(
                area.expand(8.0),
                egui::CornerRadius::same(6),
                visuals.window_fill,
            );
            painter.galley(area.min, galley, visuals.text_color());
        }
    }
}
