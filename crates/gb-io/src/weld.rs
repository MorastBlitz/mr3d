//! Vertex welding, shared by every importer.
//!
//! STL and PLY can both carry a triangle soup where every corner is written in
//! full. Merging those corners is what turns the soup into a surface with shared
//! edges; without it every edge has exactly one use and nothing downstream —
//! booleans, repair, STL export checks — can work.
//!
//! Neighbouring quantization cells are searched, because two corners closer than
//! the tolerance can still land on opposite sides of a cell boundary. A
//! single-cell lookup would silently leave the surface open.

use std::collections::HashMap;

use gb_core::{DVec3, Mesh};

/// Welding distance used when the caller does not specify one, in millimetres.
pub const DEFAULT_TOLERANCE: f64 = 1e-6;

/// Merges coincident vertices of an indexed mesh and drops collapsed triangles.
///
/// Each input vertex maps to exactly one output vertex, so the remap table is
/// computed once per vertex rather than once per corner.
pub fn weld_indexed(positions: &[DVec3], triangles: &[[usize; 3]], tolerance: f64) -> Mesh {
    let tolerance = if tolerance > 0.0 {
        tolerance
    } else {
        DEFAULT_TOLERANCE
    };
    let cell = tolerance * 2.0;

    let mut out_positions: Vec<DVec3> = Vec::with_capacity(positions.len());
    let mut lookup: HashMap<(i64, i64, i64), Vec<u32>> = HashMap::new();
    let mut remap: Vec<u32> = vec![u32::MAX; positions.len()];
    let mut indices: Vec<[u32; 3]> = Vec::with_capacity(triangles.len());

    for triangle in triangles {
        let mut welded = [0_u32; 3];

        for (slot, vertex) in triangle.iter().enumerate() {
            if remap[*vertex] == u32::MAX {
                remap[*vertex] = resolve(
                    positions[*vertex],
                    tolerance,
                    cell,
                    &mut out_positions,
                    &mut lookup,
                );
            }
            welded[slot] = remap[*vertex];
        }

        // A triangle whose corners merged has no area left; keeping it would
        // reintroduce the open edges this function exists to remove.
        if welded[0] == welded[1] || welded[1] == welded[2] || welded[0] == welded[2] {
            continue;
        }

        indices.push(welded);
    }

    Mesh::new(out_positions, indices).expect("welding only reorders existing finite vertices")
}

/// Convenience for triangle soups, where every three entries form a triangle.
pub fn weld_soup(soup: &[[DVec3; 3]], tolerance: f64) -> Mesh {
    let mut positions = Vec::with_capacity(soup.len() * 3);
    let mut triangles = Vec::with_capacity(soup.len());

    for triangle in soup {
        let base = positions.len();
        positions.extend_from_slice(triangle);
        triangles.push([base, base + 1, base + 2]);
    }

    weld_indexed(&positions, &triangles, tolerance)
}

fn resolve(
    corner: DVec3,
    tolerance: f64,
    cell: f64,
    positions: &mut Vec<DVec3>,
    lookup: &mut HashMap<(i64, i64, i64), Vec<u32>>,
) -> u32 {
    let key = quantize(corner, cell);

    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                let neighbour = (key.0 + dx, key.1 + dy, key.2 + dz);
                if let Some(candidates) = lookup.get(&neighbour) {
                    for &candidate in candidates {
                        if (positions[candidate as usize] - corner).length() <= tolerance {
                            return candidate;
                        }
                    }
                }
            }
        }
    }

    let id = positions.len() as u32;
    positions.push(corner);
    lookup.entry(key).or_default().push(id);
    id
}

fn quantize(point: DVec3, cell: f64) -> (i64, i64, i64) {
    let scale = 1.0 / cell;
    (
        (point.x * scale).round() as i64,
        (point.y * scale).round() as i64,
        (point.z * scale).round() as i64,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_soup_of_two_shared_triangles_becomes_a_welded_strip() {
        let soup = [
            [
                DVec3::ZERO,
                DVec3::new(1.0, 0.0, 0.0),
                DVec3::new(1.0, 1.0, 0.0),
            ],
            [
                DVec3::ZERO,
                DVec3::new(1.0, 1.0, 0.0),
                DVec3::new(0.0, 1.0, 0.0),
            ],
        ];

        let mesh = weld_soup(&soup, DEFAULT_TOLERANCE);

        // Six corners collapse to four, and the shared edge is now used twice.
        assert_eq!(mesh.vertex_count(), 4);
        assert_eq!(mesh.triangle_count(), 2);
        assert_eq!(mesh.topology_report().non_manifold_edges, 0);
    }

    #[test]
    fn corners_on_opposite_sides_of_a_cell_boundary_still_weld() {
        // `cell` is twice the tolerance, so x = 0.0099 and x = 0.0101 land in
        // different quantization cells while being 0.0002 apart.
        let tolerance = 0.01;
        let shared_other = DVec3::new(0.0, 200.0, 0.0);
        let third = DVec3::new(50.0, 150.0, 0.0);
        let soup = [
            [DVec3::new(0.0099, 100.0, 0.0), shared_other, third],
            [DVec3::new(0.0101, 100.0, 0.0), shared_other, third],
        ];

        let mesh = weld_soup(&soup, tolerance);

        assert_eq!(mesh.vertex_count(), 3, "the near pair should have merged");
        assert_eq!(mesh.triangle_count(), 2);
    }

    #[test]
    fn triangles_that_collapse_are_dropped() {
        // All three corners within a millimetre of each other.
        let soup = [[
            DVec3::ZERO,
            DVec3::new(0.1, 0.0, 0.0),
            DVec3::new(0.0, 0.1, 0.0),
        ]];

        let mesh = weld_soup(&soup, 1.0);

        assert_eq!(mesh.triangle_count(), 0);
        assert_eq!(mesh.vertex_count(), 1);
    }

    #[test]
    fn welding_an_indexed_mesh_keeps_the_shared_vertices() {
        let positions = vec![
            DVec3::ZERO,
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
        ];
        let mesh = weld_indexed(&positions, &[[0, 1, 2]], DEFAULT_TOLERANCE);

        assert_eq!(mesh.vertex_count(), 3);
        assert_eq!(mesh.triangle_count(), 1);
    }

    #[test]
    fn the_tolerance_is_a_distance_not_a_cell_index() {
        // Two corners 0.5 mm apart stay separate at 0.1 mm, merge at 1.0 mm.
        let soup = [[
            DVec3::ZERO,
            DVec3::new(0.5, 0.0, 0.0),
            DVec3::new(0.0, 10.0, 0.0),
        ]];

        assert_eq!(weld_soup(&soup, 0.1).vertex_count(), 3);
        assert_eq!(weld_soup(&soup, 1.0).vertex_count(), 2);
    }
}
