//! Procedural load-test geometry.
//!
//! A UV sphere is used because it has no degenerate topology issues, its
//! triangle count is exactly `segments * rings * 2`, and it fills the screen
//! with a worst-case amount of overdraw once the camera moves inside.

/// Interleaved-ready triangle data in `f32`, the layout the GPU wants.
pub struct MeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

impl MeshData {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    /// UV sphere of the given radius.
    ///
    /// `segments` runs around the equator, `rings` from pole to pole, so
    /// `(1024, 512)` yields roughly 1.05 million triangles — the target load.
    pub fn uv_sphere(segments: u32, rings: u32, radius: f32) -> Self {
        let segments = segments.max(3);
        let rings = rings.max(2);

        let mut positions = Vec::with_capacity(((segments + 1) * (rings + 1)) as usize);
        let mut normals = Vec::with_capacity(positions.capacity());

        for ring in 0..=rings {
            let phi = (ring as f32 / rings as f32) * std::f32::consts::PI;
            let (sin_phi, cos_phi) = phi.sin_cos();
            for segment in 0..=segments {
                let theta = (segment as f32 / segments as f32) * std::f32::consts::TAU;
                let (sin_theta, cos_theta) = theta.sin_cos();

                // +Y is up, matching the viewport convention of the project.
                let normal = [cos_phi * cos_theta, sin_phi, cos_phi * sin_theta];
                normals.push(normal);
                positions.push([normal[0] * radius, normal[1] * radius, normal[2] * radius]);
            }
        }

        let row = segments + 1;
        let mut indices = Vec::with_capacity((segments * rings * 6) as usize);
        for ring in 0..rings {
            for segment in 0..segments {
                let top_left = ring * row + segment;
                let bottom_left = top_left + row;
                indices.extend_from_slice(&[
                    top_left,
                    bottom_left,
                    top_left + 1,
                    top_left + 1,
                    bottom_left,
                    bottom_left + 1,
                ]);
            }
        }

        Self {
            positions,
            normals,
            indices,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangle_count_matches_requested_resolution() {
        let mesh = MeshData::uv_sphere(64, 32, 1.0);
        assert_eq!(mesh.triangle_count(), 64 * 32 * 2);
        assert_eq!(mesh.vertex_count(), 65 * 33);
    }

    #[test]
    fn indices_stay_in_bounds() {
        let mesh = MeshData::uv_sphere(16, 8, 2.0);
        let vertex_count = mesh.vertex_count() as u32;
        assert!(mesh.indices.iter().all(|&index| index < vertex_count));
    }

    #[test]
    fn sphere_vertices_lie_on_the_radius() {
        let mesh = MeshData::uv_sphere(32, 16, 3.0);
        for position in &mesh.positions {
            let length =
                (position[0] * position[0] + position[1] * position[1] + position[2] * position[2])
                    .sqrt();
            assert!((length - 3.0).abs() < 1e-5, "vertex at radius {length}");
        }
    }
}
