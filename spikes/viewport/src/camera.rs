//! Orbit camera, the same interaction model the real viewport will use.
//!
//! The view and projection matrices are written out by hand rather than taken
//! from a helper crate: glam moved its camera helpers between versions, and the
//! one thing that must never drift silently is the depth convention. wgpu wants
//! clip-space `z` in `0..1` (not OpenGL's `-1..1`), and the tests below pin that
//! down.

use glam::{Mat4, Vec3, Vec4};

pub struct OrbitCamera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,
    pub fov_y_radians: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            yaw: std::f32::consts::FRAC_PI_4,
            pitch: 0.35,
            distance: 4.0,
            target: Vec3::ZERO,
            fov_y_radians: 45.0_f32.to_radians(),
            near: 0.01,
            far: 1000.0,
        }
    }
}

impl OrbitCamera {
    pub fn eye(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        self.target + self.distance * Vec3::new(cos_pitch * sin_yaw, sin_pitch, cos_pitch * cos_yaw)
    }

    /// Right-handed look-at matrix: the camera looks down its own `-Z`.
    fn view(&self) -> Mat4 {
        let eye = self.eye();
        // `forward` points from the eye towards the target, i.e. along the
        // camera's own -Z. Using the opposite vector here silently inverts
        // depth, which the tests below catch.
        let forward = (self.target - eye).normalize();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);

        Mat4::from_cols(
            Vec4::new(right.x, up.x, -forward.x, 0.0),
            Vec4::new(right.y, up.y, -forward.y, 0.0),
            Vec4::new(right.z, up.z, -forward.z, 0.0),
            Vec4::new(-right.dot(eye), -up.dot(eye), forward.dot(eye), 1.0),
        )
    }

    /// Right-handed perspective projection mapping depth to `0..1`.
    fn projection(&self, aspect_ratio: f32) -> Mat4 {
        let aspect_ratio = aspect_ratio.max(0.01);
        let focal = 1.0 / (self.fov_y_radians * 0.5).tan();
        let depth_range = 1.0 / (self.near - self.far);

        Mat4::from_cols(
            Vec4::new(focal / aspect_ratio, 0.0, 0.0, 0.0),
            Vec4::new(0.0, focal, 0.0, 0.0),
            Vec4::new(0.0, 0.0, self.far * depth_range, -1.0),
            Vec4::new(0.0, 0.0, self.far * self.near * depth_range, 0.0),
        )
    }

    /// Combined view-projection matrix.
    pub fn view_proj(&self, aspect_ratio: f32) -> Mat4 {
        self.projection(aspect_ratio) * self.view()
    }

    /// Drag by a pixel delta.
    pub fn orbit(&mut self, delta_x: f32, delta_y: f32) {
        self.yaw -= delta_x * 0.01;
        self.pitch = (self.pitch + delta_y * 0.01).clamp(-1.54, 1.54);
    }

    /// Zoom by a scroll delta.
    pub fn zoom(&mut self, scroll: f32) {
        self.distance = (self.distance * (1.0 - scroll * 0.001)).clamp(0.2, 100.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eye_sits_at_the_orbit_distance() {
        let camera = OrbitCamera {
            distance: 7.5,
            ..Default::default()
        };
        assert!((camera.eye().length() - 7.5).abs() < 1e-5);
    }

    #[test]
    fn pitch_is_clamped_to_avoid_flipping() {
        let mut camera = OrbitCamera::default();
        camera.orbit(0.0, 10_000.0);
        assert!(camera.pitch < std::f32::consts::FRAC_PI_2);
        camera.orbit(0.0, -20_000.0);
        assert!(camera.pitch > -std::f32::consts::FRAC_PI_2);
    }

    #[test]
    fn zoom_stays_positive() {
        let mut camera = OrbitCamera::default();
        camera.zoom(100_000.0);
        assert!(camera.distance > 0.0);
    }

    /// The target sits at the centre of the screen and its depth lies inside
    /// the wgpu `0..1` range. If this fails, the whole scene is invisible and
    /// the benchmark would report a fake victory.
    #[test]
    fn projection_maps_the_target_into_ndc_with_wgpu_depth_range() {
        let camera = OrbitCamera {
            yaw: 0.0,
            pitch: 0.0,
            distance: 5.0,
            ..Default::default()
        };

        let clip = camera.view_proj(1.0) * camera.target.extend(1.0);
        let ndc = clip.truncate() / clip.w;

        assert!(ndc.x.abs() < 1e-5, "target is off-centre in x: {}", ndc.x);
        assert!(ndc.y.abs() < 1e-5, "target is off-centre in y: {}", ndc.y);
        assert!(
            (0.0..=1.0).contains(&ndc.z),
            "depth {} is outside the wgpu range",
            ndc.z
        );
    }

    #[test]
    fn near_and_far_planes_land_on_zero_and_one() {
        let camera = OrbitCamera {
            yaw: 0.0,
            pitch: 0.0,
            distance: 5.0,
            ..Default::default()
        };
        let view_proj = camera.view_proj(1.0);

        let at_near = view_proj * Vec3::new(0.0, 0.0, camera.distance - camera.near).extend(1.0);
        let at_far = view_proj * Vec3::new(0.0, 0.0, camera.distance - camera.far).extend(1.0);

        assert!((at_near.z / at_near.w).abs() < 1e-3);
        assert!(((at_far.z / at_far.w) - 1.0).abs() < 1e-3);
    }
}
