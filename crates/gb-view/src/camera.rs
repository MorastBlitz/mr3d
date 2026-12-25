//! Orbit camera.
//!
//! The matrices are written out by hand: the one thing that must never drift
//! silently is the depth convention. wgpu wants clip-space `z` in `0..1`, unlike
//! OpenGL's `-1..1`, and the tests pin that down. `f32` is deliberate here — the
//! camera never feeds back into geometry, only into the GPU.

use glam::{Mat4, Vec3};

pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,
    pub fov_y_radians: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: std::f32::consts::FRAC_PI_4,
            pitch: 0.35,
            distance: 400.0,
            target: Vec3::ZERO,
            fov_y_radians: 45.0_f32.to_radians(),
            near: 0.1,
            far: 100_000.0,
        }
    }
}

impl Camera {
    pub fn eye(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        self.target
            + self.distance * Vec3::new(cos_pitch * sin_yaw, -cos_pitch * cos_yaw, sin_pitch)
    }

    /// Frames the given bounds so the whole model is visible.
    pub fn frame(&mut self, bounds: &gb_core::Aabb) {
        if bounds.is_empty() {
            return;
        }
        self.target = bounds.center().as_vec3();
        let radius = (bounds.diagonal() * 0.5) as f32;
        // Room enough that the corners nearest to the eye stay in the picture.
        self.distance = (radius * 3.4).max(1.0);
    }

    /// Right-handed look-at matrix: the camera looks down its own `-Z`.
    fn view(&self) -> Mat4 {
        let eye = self.eye();
        let forward = (self.target - eye).normalize();
        // A camera looking straight up would make `forward` parallel to the world
        // up vector; the pitch clamp in `orbit` keeps that from happening.
        let right = forward.cross(Vec3::Z).normalize();
        let up = right.cross(forward);

        Mat4::from_cols(
            (right.x, up.x, -forward.x, 0.0).into(),
            (right.y, up.y, -forward.y, 0.0).into(),
            (right.z, up.z, -forward.z, 0.0).into(),
            (-right.dot(eye), -up.dot(eye), forward.dot(eye), 1.0).into(),
        )
    }

    /// Right-handed perspective projection mapping depth to `0..1`.
    fn projection(&self, aspect_ratio: f32) -> Mat4 {
        let aspect_ratio = aspect_ratio.max(0.01);
        let focal = 1.0 / (self.fov_y_radians * 0.5).tan();
        let depth_range = 1.0 / (self.near - self.far);

        Mat4::from_cols(
            (focal / aspect_ratio, 0.0, 0.0, 0.0).into(),
            (0.0, focal, 0.0, 0.0).into(),
            (0.0, 0.0, self.far * depth_range, -1.0).into(),
            (0.0, 0.0, self.far * self.near * depth_range, 0.0).into(),
        )
    }

    pub fn view_proj(&self, aspect_ratio: f32) -> Mat4 {
        self.projection(aspect_ratio) * self.view()
    }

    /// Drag by a pixel delta.
    pub fn orbit(&mut self, delta_x: f32, delta_y: f32) {
        self.yaw -= delta_x * 0.01;
        self.pitch = (self.pitch + delta_y * 0.01).clamp(-1.5, 1.5);
    }

    /// Pan the target in the camera's own screen plane.
    pub fn pan(&mut self, delta_x: f32, delta_y: f32) {
        let forward = (self.target - self.eye()).normalize();
        let right = forward.cross(Vec3::Z).normalize();
        let up = right.cross(forward);
        let scale = self.distance * 0.0015;
        self.target += (-right * delta_x + up * delta_y) * scale;
    }

    /// Zoom by a scroll delta.
    pub fn zoom(&mut self, scroll: f32) {
        self.distance = (self.distance * (1.0 - scroll * 0.001)).clamp(0.5, 50_000.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eye_sits_at_the_orbit_distance() {
        let camera = Camera {
            distance: 250.0,
            ..Default::default()
        };
        assert!((camera.eye().length() - 250.0).abs() < 1e-3);
    }

    #[test]
    fn pitch_is_clamped_to_avoid_flipping() {
        let mut camera = Camera::default();
        camera.orbit(0.0, 10_000.0);
        assert!(camera.pitch < std::f32::consts::FRAC_PI_2);
        camera.orbit(0.0, -20_000.0);
        assert!(camera.pitch > -std::f32::consts::FRAC_PI_2);
    }

    #[test]
    fn zoom_stays_positive() {
        let mut camera = Camera::default();
        camera.zoom(100_000.0);
        assert!(camera.distance > 0.0);
    }

    /// The target must project to the centre of the screen with depth inside
    /// wgpu's `0..1`. If this fails the viewport renders nothing, and a
    /// performance measurement would happily report a fake victory.
    #[test]
    fn projection_maps_the_target_into_ndc_with_wgpu_depth_range() {
        let camera = Camera {
            yaw: 0.0,
            pitch: 0.0,
            distance: 500.0,
            ..Default::default()
        };

        let clip = camera.view_proj(1.0) * camera.target.extend(1.0);
        let ndc = clip.truncate() / clip.w;

        assert!(ndc.x.abs() < 1e-4, "off-centre in x: {}", ndc.x);
        assert!(ndc.y.abs() < 1e-4, "off-centre in y: {}", ndc.y);
        assert!(
            (0.0..=1.0).contains(&ndc.z),
            "depth {} outside the wgpu range",
            ndc.z
        );
    }

    #[test]
    fn near_and_far_planes_land_on_zero_and_one() {
        let camera = Camera {
            yaw: 0.0,
            pitch: 0.0,
            distance: 500.0,
            ..Default::default()
        };
        let view_proj = camera.view_proj(1.0);

        // Walk along the camera's own forward direction instead of assuming an
        // axis: this camera is Z-up and therefore sits on -Y.
        let forward = (camera.target - camera.eye()).normalize();
        let near_point = (camera.eye() + forward * camera.near).extend(1.0);
        let far_point = (camera.eye() + forward * camera.far).extend(1.0);

        let at_near = view_proj * near_point;
        let at_far = view_proj * far_point;

        assert!(
            (at_near.z / at_near.w).abs() < 1e-3,
            "near plane at {}",
            at_near.z / at_near.w
        );
        assert!(
            ((at_far.z / at_far.w) - 1.0).abs() < 1e-3,
            "far plane at {}",
            at_far.z / at_far.w
        );
    }

    #[test]
    fn frame_fits_the_model() {
        let bounds = gb_core::Aabb::from_points(&[
            gb_core::DVec3::splat(-50.0),
            gb_core::DVec3::splat(50.0),
        ]);
        let mut camera = Camera::default();
        camera.frame(&bounds);

        assert!((camera.target - Vec3::ZERO).length() < 1e-5);
        assert!(camera.distance > 50.0, "camera is inside the model");
    }
}
