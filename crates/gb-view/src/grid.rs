//! Reference grid on the `XY` plane, i.e. `Z = 0` in the canonical frame.
//!
//! The grid is the only visual cue for scale that a bare mesh does not provide,
//! and in a modelling tool it is what tells the user whether a model is 10 mm or
//! 10 cm across. Lines reuse the surface vertex layout so they can share the
//! instance buffer; only the topology and the fragment shader differ.

use crate::vertex::SurfaceVertex;

/// Builds a square grid of lines centred on the origin.
///
/// `half_extent` and `spacing` are millimetres. The result feeds a `LineList`
/// topology, so the vertices come in pairs.
pub fn build(half_extent: f32, spacing: f32) -> Vec<SurfaceVertex> {
    let spacing = spacing.max(0.001);
    let steps = (half_extent / spacing).floor() as i32;
    let extent = steps as f32 * spacing;
    let normal = [0.0, 0.0, 1.0];

    let mut vertices = Vec::with_capacity(((steps * 2 + 1) as usize) * 4);

    for step in -steps..=steps {
        let offset = step as f32 * spacing;

        // Line parallel to X.
        vertices.push(SurfaceVertex {
            position: [-extent, offset, 0.0],
            normal,
        });
        vertices.push(SurfaceVertex {
            position: [extent, offset, 0.0],
            normal,
        });

        // Line parallel to Y.
        vertices.push(SurfaceVertex {
            position: [offset, -extent, 0.0],
            normal,
        });
        vertices.push(SurfaceVertex {
            position: [offset, extent, 0.0],
            normal,
        });
    }

    vertices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_count_matches_the_line_count() {
        // 21 lines per axis at spacing 10 over ±100, each line two vertices.
        let vertices = build(100.0, 10.0);
        assert_eq!(vertices.len(), 21 * 2 * 2);
        assert_eq!(vertices.len() % 2, 0, "LineList needs vertex pairs");
    }

    #[test]
    fn grid_stays_on_the_z_zero_plane() {
        for vertex in build(50.0, 5.0) {
            assert_eq!(vertex.position[2], 0.0);
        }
    }

    #[test]
    fn grid_is_symmetric_around_the_origin() {
        let extent = build(100.0, 10.0)
            .iter()
            .map(|vertex| vertex.position[0].abs().max(vertex.position[1].abs()))
            .fold(0.0_f32, f32::max);
        assert!((extent - 100.0).abs() < 1e-4);
    }

    #[test]
    fn zero_spacing_does_not_panic() {
        assert!(!build(10.0, 0.0).is_empty());
    }

    #[test]
    fn vertex_layout_is_twenty_four_bytes() {
        assert_eq!(std::mem::size_of::<SurfaceVertex>(), 24);
    }
}
