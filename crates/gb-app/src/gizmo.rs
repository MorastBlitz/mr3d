//! Screen-space transform gizmo.
//!
//! The three axis handles are projected with the *same* view-projection matrix
//! the scene uses, then drawn as a 2D overlay in egui. That avoids a second
//! render path for three lines, and it keeps the whole hit-test and drag
//! arithmetic pure and testable without a GPU.
//!
//! Dragging projects the pointer movement onto the projected axis. When an axis
//! points nearly into the screen it collapses to a few pixels and becomes
//! unusable, so [`ScreenGizmo::hit`] ignores it rather than letting the user grab
//! a handle that cannot be dragged meaningfully.

use eframe::egui::{Color32, Pos2, Rect, Vec2};
use gb_core::DVec3;
use gb_view::Camera;

/// World length of a gizmo axis as a fraction of the camera distance.
///
/// Scaling with distance keeps the handles a constant size on screen, so they do
/// not shrink to nothing when the model is zoomed out.
const AXIS_LENGTH_FRACTION: f64 = 0.15;

/// Below this projected length (in points) an axis counts as pointing away and
/// is not grabbable.
const MIN_AXIS_POINTS: f32 = 8.0;

/// Which world axis a handle belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

    pub fn unit(self) -> DVec3 {
        match self {
            Self::X => DVec3::X,
            Self::Y => DVec3::Y,
            Self::Z => DVec3::Z,
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::X => Color32::from_rgb(226, 88, 88),
            Self::Y => Color32::from_rgb(112, 196, 112),
            Self::Z => Color32::from_rgb(96, 148, 240),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}

/// The gizmo projected into viewport coordinates.
pub struct ScreenGizmo {
    /// Where the object sits on screen.
    pub origin: Pos2,
    /// Screen position of each axis tip, in [`Axis::ALL`] order.
    pub tips: [Pos2; 3],
    /// How many screen points one millimetre along each axis spans.
    pub points_per_mm: [f32; 3],
}

impl ScreenGizmo {
    /// Projects a gizmo centred on `origin` (world millimetres).
    ///
    /// Returns `None` when the centre is behind the camera, in which case there
    /// is nothing sensible to draw.
    pub fn project(camera: &Camera, rect: Rect, origin: DVec3) -> Option<Self> {
        Self::project_axes(camera, rect, origin, Axis::ALL.map(Axis::unit))
    }

    /// The same with handles along arbitrary directions, in [`Axis::ALL`] order.
    pub fn project_axes(
        camera: &Camera,
        rect: Rect,
        origin: DVec3,
        directions: [DVec3; 3],
    ) -> Option<Self> {
        let view_proj = camera.view_proj(rect.width() / rect.height().max(1.0));
        let origin_screen = project_point(&view_proj, rect, origin)?;

        let axis_mm = camera.distance as f64 * AXIS_LENGTH_FRACTION;
        let mut tips = [Pos2::ZERO; 3];
        let mut points_per_mm = [0.0_f32; 3];

        for (slot, direction) in directions.iter().enumerate() {
            let tip = project_point(&view_proj, rect, origin + *direction * axis_mm)?;
            tips[slot] = tip;
            points_per_mm[slot] = (tip - origin_screen).length() / axis_mm as f32;
        }

        Some(Self {
            origin: origin_screen,
            tips,
            points_per_mm,
        })
    }

    /// The axis whose handle is closest to `pointer`, if any is within `slack`.
    pub fn hit(&self, pointer: Pos2, slack: f32) -> Option<Axis> {
        let mut best: Option<(f32, Axis)> = None;

        for axis in Axis::ALL {
            let slot = axis.index();
            let tip = self.tips[slot];
            if (tip - self.origin).length() < MIN_AXIS_POINTS {
                continue;
            }

            let distance = distance_to_segment(pointer, self.origin, tip);
            if distance <= slack && best.is_none_or(|(best_distance, _)| distance < best_distance) {
                best = Some((distance, axis));
            }
        }

        best.map(|(_, axis)| axis)
    }

    /// Unit direction of an axis on screen, for projecting a drag.
    pub fn direction(&self, axis: Axis) -> Option<Vec2> {
        let delta = self.tips[axis.index()] - self.origin;
        (delta.length() > MIN_AXIS_POINTS).then(|| delta.normalized())
    }
}

/// Turns a pointer movement into millimetres along one screen-space direction.
///
/// `points_per_mm` comes from the projection, so the same drag feels the same at
/// any zoom level.
/// Applies a drag distance along one axis, snapped to `snap` millimetres.
///
/// A `snap` of zero means free movement. Snapping rounds rather than truncates,
/// so dragging back and forth around a grid line feels symmetric instead of
/// sticking to the lower value.
pub fn snapped_translation(base: DVec3, axis: Axis, millimetres: f64, snap: f64) -> DVec3 {
    let stepped = if snap > 0.0 {
        (millimetres / snap).round() * snap
    } else {
        millimetres
    };
    base + axis.unit() * stepped
}

/// The ray from the eye through a screen point: origin and direction.
pub fn ray(camera: &Camera, rect: Rect, pointer: Pos2) -> Option<(DVec3, DVec3)> {
    let inverse = camera
        .view_proj(rect.width() / rect.height().max(1.0))
        .inverse();
    if !inverse.is_finite() {
        return None;
    }

    let ndc_x = ((pointer.x - rect.min.x) / rect.width()) * 2.0 - 1.0;
    // Screen y grows downwards, NDC y grows upwards.
    let ndc_y = 1.0 - ((pointer.y - rect.min.y) / rect.height()) * 2.0;

    let near = unproject(&inverse, ndc_x, ndc_y, 0.0)?;
    let far = unproject(&inverse, ndc_x, ndc_y, 1.0)?;
    Some((near, (far - near).normalize()))
}

/// Where a screen point hits the world `z = 0` plane, in millimetres.
///
/// This is what a drag that starts on a body uses to slide it across the base
/// plane, the way 3D Builder moves an object. Returns `None` when the ray runs
/// parallel to the plane, which is the case whenever the camera looks along the
/// horizon; there is no sensible answer then, so the caller does nothing.
pub fn ground_point(camera: &Camera, rect: Rect, pointer: Pos2) -> Option<DVec3> {
    let (near, direction) = ray(camera, rect, pointer)?;
    if direction.z.abs() < 1e-6 {
        return None;
    }

    let t = -near.z / direction.z;
    Some(near + direction * t)
}

fn unproject(inverse: &glam::Mat4, ndc_x: f32, ndc_y: f32, depth: f32) -> Option<DVec3> {
    let clip = *inverse * glam::Vec4::new(ndc_x, ndc_y, depth, 1.0);
    if clip.w.abs() < 1e-9 {
        return None;
    }
    let world = clip.truncate() / clip.w;
    Some(DVec3::new(world.x as f64, world.y as f64, world.z as f64))
}

/// Rounds every component of an offset to the nearest multiple of `snap`.
pub fn snap_vector(offset: DVec3, snap: f64) -> DVec3 {
    if snap <= 0.0 {
        return offset;
    }
    DVec3::new(
        (offset.x / snap).round() * snap,
        (offset.y / snap).round() * snap,
        (offset.z / snap).round() * snap,
    )
}

/// Where a world point appears, or `None` behind the camera.
pub fn screen_point(camera: &Camera, rect: Rect, world: DVec3) -> Option<Pos2> {
    let view_proj = camera.view_proj(rect.width() / rect.height().max(1.0));
    project_point(&view_proj, rect, world)
}

/// The rotation ring around `axis`, as a closed line on screen.
pub fn ring(camera: &Camera, rect: Rect, centre: DVec3, axis: Axis) -> Option<Vec<Pos2>> {
    let radius = camera.distance as f64 * AXIS_LENGTH_FRACTION;
    let (first, second) = match axis {
        Axis::X => (DVec3::Y, DVec3::Z),
        Axis::Y => (DVec3::Z, DVec3::X),
        Axis::Z => (DVec3::X, DVec3::Y),
    };
    (0..64)
        .map(|step| {
            let angle = f64::from(step) / 64.0 * std::f64::consts::TAU;
            let offset = (first * angle.cos() + second * angle.sin()) * radius;
            screen_point(camera, rect, centre + offset)
        })
        .collect()
}

/// Shortest distance from `point` to a closed line.
pub fn ring_distance(ring: &[Pos2], point: Pos2) -> f32 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(start, end)| distance_to_segment(point, *start, *end))
        .fold(f32::INFINITY, f32::min)
}

/// How far the pointer went around `centre`, in degrees about the ring's axis,
/// between -180 and 180. Screen y points down, so seen from the front of the
/// axis a positive rotation runs against the screen angle.
pub fn rotation_degrees(centre: Pos2, from: Pos2, to: Pos2, toward_viewer: bool) -> f64 {
    let angle = |point: Pos2| f64::from((point - centre).angle()).to_degrees();
    let swept = (angle(to) - angle(from) + 540.0).rem_euclid(360.0) - 180.0;
    if toward_viewer { -swept } else { swept }
}

/// Scale factor for dragging the end of an axis handle: twice as far from the
/// origin along the handle is twice the size.
pub fn axis_factor(origin: Pos2, tip: Pos2, from: Pos2, to: Pos2) -> f64 {
    let handle = tip - origin;
    let length = handle.length();
    if length < 1.0 {
        return 1.0;
    }
    1.0 + f64::from((to - from).dot(handle / length) / length)
}

/// Screen rectangle enclosing a world-space box, for the selection frame.
///
/// Corners behind the camera are skipped. When every corner is behind it, there
/// is nothing to frame and the result is `None` rather than an inverted rect.
pub fn bounds_rect(camera: &Camera, rect: Rect, bounds: &gb_core::Aabb) -> Option<Rect> {
    if bounds.is_empty() {
        return None;
    }
    let view_proj = camera.view_proj(rect.width() / rect.height().max(1.0));

    let mut min = Pos2::new(f32::INFINITY, f32::INFINITY);
    let mut max = Pos2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
    let mut any = false;

    for corner in bounds.corners() {
        let Some(point) = project_point(&view_proj, rect, corner) else {
            continue;
        };
        any = true;
        min = min.min(point);
        max = max.max(point);
    }

    any.then(|| Rect::from_min_max(min, max))
}

/// The four corners of a screen rectangle, clockwise from the top left.
pub fn corners(rect: Rect) -> [Pos2; 4] {
    [
        rect.min,
        Pos2::new(rect.max.x, rect.min.y),
        rect.max,
        Pos2::new(rect.min.x, rect.max.y),
    ]
}

/// Which corner handle of `rect` is under `pointer`, if any.
pub fn corner_hit(rect: Rect, pointer: Pos2, slack: f32) -> Option<usize> {
    let mut best: Option<(f32, usize)> = None;

    for (index, corner) in corners(rect).into_iter().enumerate() {
        let distance = (pointer - corner).length();
        if distance <= slack && best.is_none_or(|(best_distance, _)| distance < best_distance) {
            best = Some((distance, index));
        }
    }

    best.map(|(_, index)| index)
}

/// Scale factor for dragging a corner from `grab` to `current` around `center`.
///
/// The ratio of the distances is used rather than an absolute offset, so the
/// handle stays under the cursor: moving a corner twice as far from the centre
/// doubles the body.
pub fn scale_factor(grab: Pos2, current: Pos2, center: Pos2) -> f64 {
    let original = (grab - center).length();
    if original < 1.0 {
        return 1.0;
    }

    let factor = ((current - center).length() / original) as f64;
    if factor.is_finite() && factor > 0.0 {
        factor
    } else {
        1.0
    }
}

/// Rounds a scale factor to the nearest `step`, never below `min`.
///
/// Without the step a drag lands on values like 1.0374; the inspector then shows
/// a scale the user can neither read nor reproduce.
pub fn snap_scale(factor: f64, step: f64, min: f64) -> f64 {
    let min = min.max(0.001);
    if !factor.is_finite() {
        return min.max(1.0);
    }

    let stepped = if step > 0.0 {
        (factor / step).round() * step
    } else {
        factor
    };

    stepped.max(min)
}

pub fn drag_millimetres(from: Pos2, to: Pos2, direction: Vec2, points_per_mm: f32) -> f64 {
    if points_per_mm <= 1e-6 {
        return 0.0;
    }
    let delta = to - from;
    let along = delta.x * direction.x + delta.y * direction.y;
    (along / points_per_mm) as f64
}

fn project_point(view_proj: &glam::Mat4, rect: Rect, world: DVec3) -> Option<Pos2> {
    let clip = *view_proj * world.as_vec3().extend(1.0);
    if clip.w <= 1e-6 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;

    Some(Pos2::new(
        rect.min.x + (ndc.x * 0.5 + 0.5) * rect.width(),
        // Screen y grows downwards, NDC y grows upwards.
        rect.min.y + (0.5 - ndc.y * 0.5) * rect.height(),
    ))
}

/// Shortest distance from `point` to the segment `start`–`end`.
fn distance_to_segment(point: Pos2, start: Pos2, end: Pos2) -> f32 {
    let segment = end - start;
    let length_squared = segment.length_sq();
    if length_squared <= 1e-6 {
        return (point - start).length();
    }

    let relative = point - start;
    let t = ((relative.x * segment.x + relative.y * segment.y) / length_squared).clamp(0.0, 1.0);
    (relative - segment * t).length()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic() -> ScreenGizmo {
        ScreenGizmo {
            origin: Pos2::new(100.0, 100.0),
            tips: [
                Pos2::new(200.0, 100.0),
                Pos2::new(100.0, 0.0),
                Pos2::new(100.0, 160.0),
            ],
            points_per_mm: [10.0, 10.0, 6.0],
        }
    }

    #[test]
    fn distance_to_segment_handles_ends_and_middle() {
        let start = Pos2::new(0.0, 0.0);
        let end = Pos2::new(100.0, 0.0);

        assert!((distance_to_segment(Pos2::new(50.0, 10.0), start, end) - 10.0).abs() < 1e-4);
        // Beyond the end the distance is measured to the end point.
        assert!((distance_to_segment(Pos2::new(130.0, 0.0), start, end) - 30.0).abs() < 1e-4);
        assert!((distance_to_segment(Pos2::new(-30.0, 0.0), start, end) - 30.0).abs() < 1e-4);
    }

    #[test]
    fn hit_prefers_the_closest_axis() {
        let gizmo = synthetic();
        // Just above the X axis line, far from Y and Z.
        assert_eq!(gizmo.hit(Pos2::new(150.0, 103.0), 10.0), Some(Axis::X));
        // Just left of the Y axis line.
        assert_eq!(gizmo.hit(Pos2::new(97.0, 50.0), 10.0), Some(Axis::Y));
        // Below the origin along Z.
        assert_eq!(gizmo.hit(Pos2::new(103.0, 140.0), 10.0), Some(Axis::Z));
    }

    #[test]
    fn hit_returns_none_when_nothing_is_close() {
        let gizmo = synthetic();
        assert_eq!(gizmo.hit(Pos2::new(400.0, 400.0), 10.0), None);
    }

    #[test]
    fn hit_ignores_axes_that_point_into_the_screen() {
        let mut gizmo = synthetic();
        // Every axis collapsed to a couple of pixels means the camera looks
        // straight down one of them; nothing is grabbable, and returning a
        // handle would promise a drag that cannot work.
        for slot in 0..3 {
            gizmo.tips[slot] = gizmo.origin + Vec2::new(1.0, 2.0);
        }
        assert_eq!(gizmo.hit(gizmo.origin, 10.0), None);
    }

    #[test]
    fn drag_along_the_axis_becomes_millimetres() {
        // 10 points per mm, so 40 points of movement is 4 mm.
        let millimetres = drag_millimetres(
            Pos2::new(0.0, 0.0),
            Pos2::new(40.0, 0.0),
            Vec2::new(1.0, 0.0),
            10.0,
        );
        assert!((millimetres - 4.0).abs() < 1e-5);
    }

    #[test]
    fn movement_across_the_axis_is_ignored() {
        let millimetres = drag_millimetres(
            Pos2::new(0.0, 0.0),
            Pos2::new(0.0, 40.0),
            Vec2::new(1.0, 0.0),
            10.0,
        );
        assert!(millimetres.abs() < 1e-5);
    }

    #[test]
    fn dragging_snaps_to_the_grid() {
        let base = DVec3::new(10.0, 0.0, 0.0);
        // 2.4 mm of movement snaps to the nearest whole millimetre.
        let moved = snapped_translation(base, Axis::X, 2.4, 1.0);
        assert!((moved.x - 12.0).abs() < 1e-9);
        assert_eq!(moved.y, 0.0, "other axes must not move");
        assert_eq!(moved.z, 0.0);
    }

    #[test]
    fn snapping_is_symmetric_around_a_grid_line() {
        let base = DVec3::ZERO;
        assert!((snapped_translation(base, Axis::Z, -2.6, 1.0).z + 3.0).abs() < 1e-9);
        assert!((snapped_translation(base, Axis::Z, -2.4, 1.0).z + 2.0).abs() < 1e-9);
    }

    #[test]
    fn zero_snap_moves_freely() {
        let moved = snapped_translation(DVec3::ZERO, Axis::Y, 3.7, 0.0);
        assert!((moved.y - 3.7).abs() < 1e-9);
    }

    #[test]
    fn a_degenerate_projection_does_not_produce_garbage() {
        assert_eq!(
            drag_millimetres(
                Pos2::ZERO,
                Pos2::new(100.0, 100.0),
                Vec2::new(1.0, 0.0),
                0.0
            ),
            0.0
        );
    }

    #[test]
    fn the_screen_centre_hits_the_ground_at_the_camera_target() {
        let camera = Camera::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));

        let point = ground_point(&camera, rect, rect.center()).expect("the centre ray hits z = 0");

        assert!(point.z.abs() < 1e-3, "z = {}", point.z);
        assert!(
            (point.x - camera.target.x as f64).abs() < 1.0,
            "x = {}",
            point.x
        );
        assert!(
            (point.y - camera.target.y as f64).abs() < 1.0,
            "y = {}",
            point.y
        );
    }

    #[test]
    fn dragging_down_the_screen_walks_the_ground_point_away() {
        let camera = Camera::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));

        let centre = ground_point(&camera, rect, rect.center()).expect("centre hits the plane");
        let lower = ground_point(&camera, rect, rect.center() + Vec2::new(0.0, 100.0))
            .expect("lower point hits the plane");

        assert!(lower.z.abs() < 1e-3, "z = {}", lower.z);
        assert!(lower.distance(centre) > 10.0);
    }

    #[test]
    fn a_camera_looking_along_the_horizon_has_no_ground_point() {
        let camera = Camera {
            pitch: 0.0,
            ..Default::default()
        };
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));

        assert!(ground_point(&camera, rect, rect.center()).is_none());
    }

    #[test]
    fn snap_vector_rounds_every_component() {
        let snapped = snap_vector(DVec3::new(2.4, -2.6, 7.0), 1.0);

        assert!((snapped.x - 2.0).abs() < 1e-9);
        assert!((snapped.y + 3.0).abs() < 1e-9);
        assert!((snapped.z - 7.0).abs() < 1e-9);
    }

    #[test]
    fn the_selection_frame_stays_inside_the_viewport() {
        let camera = Camera::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let bounds = gb_core::Aabb::from_points(&[DVec3::splat(-50.0), DVec3::splat(50.0)]);

        let frame = bounds_rect(&camera, rect, &bounds).expect("the box is visible");

        assert!(frame.width() > 10.0 && frame.height() > 10.0);
        assert!(frame.min.x >= rect.min.x - 0.5 && frame.max.x <= rect.max.x + 0.5);
        assert!(frame.min.y >= rect.min.y - 0.5 && frame.max.y <= rect.max.y + 0.5);
    }

    #[test]
    fn an_empty_box_has_no_frame() {
        let camera = Camera::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));

        assert!(bounds_rect(&camera, rect, &gb_core::Aabb::empty()).is_none());
    }

    #[test]
    fn projecting_the_camera_target_puts_the_gizmo_in_the_middle() {
        let mut camera = Camera::default();
        camera.frame(&gb_core::Aabb::from_points(&[
            DVec3::splat(-50.0),
            DVec3::splat(50.0),
        ]));
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));

        let gizmo = ScreenGizmo::project(&camera, rect, DVec3::ZERO).expect("target is visible");

        assert!((gizmo.origin.x - 400.0).abs() < 1.0, "{}", gizmo.origin.x);
        assert!((gizmo.origin.y - 300.0).abs() < 1.0, "{}", gizmo.origin.y);
        // All three axes must be long enough to grab.
        for (slot, axis) in Axis::ALL.iter().enumerate() {
            assert!(
                (gizmo.tips[slot] - gizmo.origin).length() >= MIN_AXIS_POINTS,
                "axis {} collapsed",
                axis.label()
            );
        }
    }

    #[test]
    fn corners_run_clockwise_from_the_top_left() {
        let rect = Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(110.0, 220.0));
        let corners = corners(rect);

        assert_eq!(corners[0], Pos2::new(10.0, 20.0));
        assert_eq!(corners[1], Pos2::new(110.0, 20.0));
        assert_eq!(corners[2], Pos2::new(110.0, 220.0));
        assert_eq!(corners[3], Pos2::new(10.0, 220.0));
    }

    #[test]
    fn a_corner_handle_is_only_grabbable_near_the_corner() {
        let rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(100.0, 100.0));

        assert_eq!(corner_hit(rect, Pos2::new(4.0, 4.0), 10.0), Some(0));
        assert_eq!(corner_hit(rect, Pos2::new(97.0, 97.0), 10.0), Some(2));
        assert_eq!(corner_hit(rect, Pos2::new(50.0, 50.0), 10.0), None);
    }

    #[test]
    fn dragging_a_corner_twice_as_far_doubles_the_body() {
        let center = Pos2::new(100.0, 100.0);
        let grab = Pos2::new(150.0, 100.0);
        let current = Pos2::new(200.0, 100.0);

        assert!((scale_factor(grab, current, center) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn dragging_towards_the_centre_shrinks_without_flipping() {
        let center = Pos2::new(100.0, 100.0);
        let grab = Pos2::new(150.0, 100.0);

        // Straight through the centre: the distance is positive, so the factor
        // must stay positive instead of turning the body inside out.
        let factor = scale_factor(grab, Pos2::new(50.0, 100.0), center);
        assert!((factor - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_grab_at_the_centre_does_not_divide_by_zero() {
        let center = Pos2::new(100.0, 100.0);
        assert_eq!(scale_factor(center, Pos2::new(200.0, 100.0), center), 1.0);
    }

    #[test]
    fn the_scale_factor_is_snapped_and_clamped() {
        assert!((snap_scale(1.0374, 0.01, 0.01) - 1.04).abs() < 1e-9);
        assert!((snap_scale(0.001, 0.01, 0.01) - 0.01).abs() < 1e-9);
        assert!((snap_scale(-4.0, 0.01, 0.01) - 0.01).abs() < 1e-9);
    }

    #[test]
    fn dragging_around_a_ring_that_faces_the_viewer_turns_the_right_way() {
        let centre = Pos2::new(0.0, 0.0);
        let right = Pos2::new(10.0, 0.0);
        let up = Pos2::new(0.0, -10.0);

        // Counter-clockwise on screen is positive when the axis faces us.
        assert!((rotation_degrees(centre, right, up, true) - 90.0).abs() < 1e-4);
        assert!((rotation_degrees(centre, right, up, false) + 90.0).abs() < 1e-4);
    }

    #[test]
    fn crossing_the_left_side_does_not_jump_a_full_turn() {
        let centre = Pos2::new(0.0, 0.0);
        let swept = rotation_degrees(centre, Pos2::new(-10.0, 1.0), Pos2::new(-10.0, -1.0), false);
        assert!(swept.abs() < 20.0, "{swept}");
    }

    #[test]
    fn an_axis_handle_scales_by_the_distance_along_it() {
        let origin = Pos2::new(0.0, 0.0);
        let tip = Pos2::new(50.0, 0.0);
        let factor = axis_factor(origin, tip, tip, Pos2::new(100.0, 30.0));
        assert!((factor - 2.0).abs() < 1e-6);
    }
}
