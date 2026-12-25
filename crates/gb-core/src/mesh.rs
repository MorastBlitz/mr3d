//! The indexed triangle mesh, i.e. the value that crosses every layer boundary.
//!
//! The representation is deliberately a shared-vertex triangle soup rather than
//! a half-edge structure: it is what every file format and every GPU buffer
//! wants, it is cheap to clone behind an `Arc`, and the half-edge view is built
//! on demand by the operators that actually need adjacency.
//!
//! [`Mesh`] enforces its construction invariants, so downstream code never has
//! to defend against out-of-range indices or non-finite coordinates.

use std::collections::HashMap;

use glam::{DMat4, DVec3};

use crate::error::{GbError, Result};
use crate::math::Aabb;

/// Twice the triangle area below which a triangle is considered degenerate.
///
/// With millimetre units this treats anything slimmer than roughly `1e-9 mm^2`
/// as junk. Such triangles carry no usable normal and poison edge-adjacency
/// tests, so repair and CSG both want them gone.
const DEGENERATE_DOUBLE_AREA: f64 = 1e-9;

/// Render-ready geometry: positions, per-corner normals and indices.
///
/// Produced by [`Mesh::shaded`]. Positions may repeat, because a corner on a
/// hard edge needs one vertex per adjacent face.
pub struct ShadedMesh {
    pub positions: Vec<DVec3>,
    pub normals: Vec<DVec3>,
    pub indices: Vec<u32>,
}

/// An indexed triangle mesh with canonical units (millimetres) and `+Z` up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    positions: Vec<DVec3>,
    triangles: Vec<[u32; 3]>,
}

impl Mesh {
    /// Builds a mesh, validating indices and coordinates.
    ///
    /// An empty mesh (no vertices, no triangles) is valid and represents
    /// "nothing".
    pub fn new(positions: Vec<DVec3>, triangles: Vec<[u32; 3]>) -> Result<Self> {
        let vertex_count = positions.len();

        if let Some(index) = positions.iter().position(|p| !p.is_finite()) {
            return Err(GbError::InvalidMesh(format!(
                "vertex {index} has a non-finite coordinate"
            )));
        }

        let out_of_range = triangles
            .iter()
            .enumerate()
            .find_map(|(triangle_index, tri)| {
                tri.iter()
                    .copied()
                    .find(|&vertex| vertex as usize >= vertex_count)
                    .map(|bad_vertex| (triangle_index, bad_vertex))
            });

        if let Some((triangle_index, bad_vertex)) = out_of_range {
            return Err(GbError::InvalidMesh(format!(
                "triangle {triangle_index} references vertex {bad_vertex} but the mesh has {vertex_count} vertices"
            )));
        }

        Ok(Self {
            positions,
            triangles,
        })
    }

    /// An empty mesh.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Vertex positions in millimetres.
    pub fn positions(&self) -> &[DVec3] {
        &self.positions
    }

    /// Triangle vertex indices, counter-clockwise when seen from outside.
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }

    /// Number of vertices.
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    /// True when the mesh has no triangles.
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    /// The corner positions of triangle `index`.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range; indices come from iteration over
    /// [`Mesh::triangles`].
    pub fn triangle_vertices(&self, index: usize) -> [DVec3; 3] {
        let tri = self.triangles[index];
        [
            self.positions[tri[0] as usize],
            self.positions[tri[1] as usize],
            self.positions[tri[2] as usize],
        ]
    }

    /// The tight bounding box, empty for an empty mesh.
    pub fn bounds(&self) -> Aabb {
        Aabb::from_points(&self.positions)
    }

    /// Area-weighted outward normal of triangle `index`.
    ///
    /// Returns `None` for a degenerate triangle, where no direction exists.
    pub fn triangle_normal(&self, index: usize) -> Option<DVec3> {
        let [a, b, c] = self.triangle_vertices(index);
        let normal = (b - a).cross(c - a);
        if normal.length_squared() <= DEGENERATE_DOUBLE_AREA * DEGENERATE_DOUBLE_AREA {
            None
        } else {
            Some(normal.normalize())
        }
    }

    /// Enclosed volume via the divergence theorem.
    ///
    /// Positive for counter-clockwise outward winding, negative if the mesh is
    /// inside out, and meaningless for a mesh that is not closed. Callers
    /// check [`Mesh::is_watertight`] first when the sign matters.
    pub fn signed_volume(&self) -> f64 {
        self.triangles
            .iter()
            .map(|tri| {
                let a = self.positions[tri[0] as usize];
                let b = self.positions[tri[1] as usize];
                let c = self.positions[tri[2] as usize];
                a.dot(b.cross(c)) / 6.0
            })
            .sum()
    }

    /// Total surface area.
    pub fn surface_area(&self) -> f64 {
        self.triangles
            .iter()
            .map(|tri| {
                let a = self.positions[tri[0] as usize];
                let b = self.positions[tri[1] as usize];
                let c = self.positions[tri[2] as usize];
                (b - a).cross(c - a).length() * 0.5
            })
            .sum()
    }

    /// Geometry prepared for rendering: hard edges preserved, smooth surfaces
    /// kept smooth.
    ///
    /// A face and its neighbour contribute to a shared normal only if their
    /// normals differ by less than `crease_angle_degrees`. Above that angle the
    /// corner keeps its own normal, so a cube keeps crisp edges while a
    /// tessellated cylinder stays smooth. Without this, every box renders as a
    /// rounded pillow, because a single averaged normal cannot represent a
    /// 90-degree corner.
    ///
    /// The result is de-indexed in the sense that one position may appear
    /// several times with different normals, which is exactly what a GPU vertex
    /// buffer needs.
    pub fn shaded(&self, crease_angle_degrees: f64) -> ShadedMesh {
        let cos_crease = crease_angle_degrees.clamp(0.0, 180.0).to_radians().cos();

        let face_normals: Vec<DVec3> = (0..self.triangles.len())
            .map(|triangle| {
                let [a, b, c] = self.triangle_vertices(triangle);
                let cross = (b - a).cross(c - a);
                if cross.length_squared() > 0.0 {
                    cross.normalize()
                } else {
                    DVec3::ZERO
                }
            })
            .collect();

        // Which triangles touch each vertex.
        let mut incident: Vec<Vec<u32>> = vec![Vec::new(); self.positions.len()];
        for (triangle, corners) in self.triangles.iter().enumerate() {
            for &corner in corners {
                incident[corner as usize].push(triangle as u32);
            }
        }

        let mut positions = Vec::new();
        let mut normals = Vec::new();
        let mut indices = Vec::with_capacity(self.triangles.len() * 3);
        // Deduplicate by (position index, quantised normal) so corners that
        // resolve to the same normal share one GPU vertex.
        let mut lookup: HashMap<(u32, i64, i64, i64), u32> = HashMap::new();

        for (triangle, corners) in self.triangles.iter().enumerate() {
            let reference = face_normals[triangle];

            for &corner in corners {
                let mut sum = DVec3::ZERO;

                for &neighbour in &incident[corner as usize] {
                    let normal = face_normals[neighbour as usize];
                    if normal == DVec3::ZERO || normal.dot(reference) < cos_crease {
                        continue;
                    }
                    sum += normal * self.corner_angle(neighbour as usize, corner);
                }

                let normal = if sum.length_squared() > 0.0 {
                    sum.normalize()
                } else {
                    reference
                };

                let key = (
                    corner,
                    (normal.x * 1024.0).round() as i64,
                    (normal.y * 1024.0).round() as i64,
                    (normal.z * 1024.0).round() as i64,
                );

                let index = *lookup.entry(key).or_insert_with(|| {
                    positions.push(self.positions[corner as usize]);
                    normals.push(normal);
                    (positions.len() - 1) as u32
                });
                indices.push(index);
            }
        }

        ShadedMesh {
            positions,
            normals,
            indices,
        }
    }

    /// Interior angle of `triangle` at the corner occupied by `vertex`.
    fn corner_angle(&self, triangle: usize, vertex: u32) -> f64 {
        let corners = self.triangles[triangle];
        let Some(slot) = corners.iter().position(|corner| *corner == vertex) else {
            return 0.0;
        };
        let centre = self.positions[vertex as usize];
        let first = self.positions[corners[(slot + 1) % 3] as usize];
        let second = self.positions[corners[(slot + 2) % 3] as usize];
        (first - centre).angle_between(second - centre)
    }

    /// The same surface with `matrix` applied to every vertex.
    ///
    /// Used to bake a body's placement into world space before handing the mesh
    /// to the kernel or a file writer, both of which work without transforms.
    /// The matrix is assumed to be finite; a NaN would be a caller bug, and
    /// [`Mesh::new`] would reject the result anyway.
    pub fn transformed(&self, matrix: DMat4) -> Mesh {
        let positions = self
            .positions
            .iter()
            .map(|position| matrix.transform_point3(*position))
            .collect();

        Mesh::new(positions, self.triangles.clone()).unwrap_or_else(|_| Mesh::empty())
    }

    /// Per-vertex normals for smooth shading, one per entry in
    /// [`Mesh::positions`].
    ///
    /// The contribution of each incident triangle is its unit normal weighted by
    /// the interior angle at that vertex. Angle weighting is used rather than
    /// triangle area because it does not depend on how a face happens to be
    /// triangulated: summing un-normalised cross products gives a vertex on a
    /// quad split into two triangles double weight from that quad, which tilts
    /// the normal visibly on a cube. Vertices with no usable incident triangle
    /// get a zero vector rather than a NaN.
    pub fn vertex_normals(&self) -> Vec<DVec3> {
        let mut normals = vec![DVec3::ZERO; self.positions.len()];

        for tri in &self.triangles {
            let a = self.positions[tri[0] as usize];
            let b = self.positions[tri[1] as usize];
            let c = self.positions[tri[2] as usize];

            let cross = (b - a).cross(c - a);
            if cross.length_squared() == 0.0 {
                // Collinear or repeated corners: no direction and no angles.
                continue;
            }
            let unit = cross.normalize();

            normals[tri[0] as usize] += unit * (b - a).angle_between(c - a);
            normals[tri[1] as usize] += unit * (c - b).angle_between(a - b);
            normals[tri[2] as usize] += unit * (a - c).angle_between(b - c);
        }

        for normal in &mut normals {
            *normal = if normal.length_squared() > 0.0 {
                normal.normalize()
            } else {
                DVec3::ZERO
            };
        }

        normals
    }

    /// Full edge-adjacency diagnosis.
    pub fn topology_report(&self) -> TopologyReport {
        let mut edges: HashMap<(u32, u32), EdgeUse> =
            HashMap::with_capacity(self.triangles.len().saturating_mul(3));
        let mut degenerate_triangles = 0;

        for tri in &self.triangles {
            if self.is_triangle_degenerate(tri) {
                degenerate_triangles += 1;
            }

            for corner in 0..3 {
                let from = tri[corner];
                let to = tri[(corner + 1) % 3];
                if from == to {
                    // Already counted as degenerate; a repeated index cannot
                    // form an edge.
                    continue;
                }
                let key = if from < to { (from, to) } else { (to, from) };
                let used = edges.entry(key).or_default();
                if from < to {
                    used.forward += 1;
                } else {
                    used.backward += 1;
                }
            }
        }

        let mut open_edges = 0;
        let mut non_manifold_edges = 0;
        let mut inconsistently_oriented_edges = 0;

        for used in edges.values() {
            match used.forward + used.backward {
                0 => unreachable!("edges are only inserted with at least one use"),
                1 => open_edges += 1,
                2 => {
                    // Two uses of the same edge must run in opposite directions
                    // for the surface to be consistently oriented.
                    if used.forward != 1 || used.backward != 1 {
                        inconsistently_oriented_edges += 1;
                    }
                }
                _ => non_manifold_edges += 1,
            }
        }

        TopologyReport {
            triangles: self.triangles.len(),
            edges: edges.len(),
            open_edges,
            non_manifold_edges,
            inconsistently_oriented_edges,
            degenerate_triangles,
        }
    }

    /// True when the mesh is a closed, manifold, consistently oriented surface
    /// with no degenerate triangles, and encloses a volume.
    pub fn is_watertight(&self) -> bool {
        self.topology_report().is_watertight()
    }

    /// Returns [`GbError::NotWatertight`] unless the mesh is watertight.
    pub fn require_watertight(&self) -> Result<()> {
        let report = self.topology_report();
        if report.is_watertight() {
            Ok(())
        } else {
            Err(GbError::NotWatertight {
                open_edges: report.open_edges + report.inconsistently_oriented_edges,
                non_manifold_edges: report.non_manifold_edges,
            })
        }
    }

    fn is_triangle_degenerate(&self, tri: &[u32; 3]) -> bool {
        if tri[0] == tri[1] || tri[1] == tri[2] || tri[0] == tri[2] {
            return true;
        }
        let a = self.positions[tri[0] as usize];
        let b = self.positions[tri[1] as usize];
        let c = self.positions[tri[2] as usize];
        (b - a).cross(c - a).length() <= DEGENERATE_DOUBLE_AREA
    }
}

/// How often an undirected edge is used, split by direction.
#[derive(Clone, Copy, Debug, Default)]
struct EdgeUse {
    forward: u32,
    backward: u32,
}

/// The result of [`Mesh::topology_report`].
///
/// Counts, not a verdict, so the UI can explain *why* an import is unusable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TopologyReport {
    pub triangles: usize,
    pub edges: usize,
    /// Edges used by exactly one triangle: holes or unshared seams.
    pub open_edges: usize,
    /// Edges shared by three or more triangles: non-manifold junctions.
    pub non_manifold_edges: usize,
    /// Edges whose two triangles wind the same way: flipped normals.
    pub inconsistently_oriented_edges: usize,
    /// Zero-area or repeated-index triangles.
    pub degenerate_triangles: usize,
}

impl TopologyReport {
    /// True when every edge is shared by at most two triangles and the winding
    /// is consistent. A manifold-with-boundary surface passes this; it is the
    /// weaker precondition that repair tools start from.
    pub fn is_manifold_oriented(&self) -> bool {
        self.triangles > 0
            && self.non_manifold_edges == 0
            && self.inconsistently_oriented_edges == 0
            && self.degenerate_triangles == 0
    }

    /// True when the surface is closed, manifold and consistently oriented.
    pub fn is_watertight(&self) -> bool {
        self.triangles > 0
            && self.open_edges == 0
            && self.non_manifold_edges == 0
            && self.inconsistently_oriented_edges == 0
            && self.degenerate_triangles == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit cube with outward (counter-clockwise seen from outside) winding.
    fn unit_cube() -> Mesh {
        let positions = vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, 0.0, 1.0),
            DVec3::new(1.0, 0.0, 1.0),
            DVec3::new(1.0, 1.0, 1.0),
            DVec3::new(0.0, 1.0, 1.0),
        ];
        let triangles = vec![
            [0, 3, 2],
            [0, 2, 1], // -Z
            [4, 5, 6],
            [4, 6, 7], // +Z
            [0, 1, 5],
            [0, 5, 4], // -Y
            [3, 7, 6],
            [3, 6, 2], // +Y
            [0, 4, 7],
            [0, 7, 3], // -X
            [1, 2, 6],
            [1, 6, 5], // +X
        ];
        Mesh::new(positions, triangles).expect("cube must be valid")
    }

    #[test]
    fn empty_mesh_is_valid_and_watertightness_is_false() {
        let mesh = Mesh::empty();
        assert!(mesh.is_empty());
        assert_eq!(mesh.vertex_count(), 0);
        assert!(!mesh.is_watertight());
        assert!(mesh.bounds().is_empty());
    }

    #[test]
    fn unit_cube_has_expected_measurements() {
        let cube = unit_cube();
        assert_eq!(cube.vertex_count(), 8);
        assert_eq!(cube.triangle_count(), 12);
        assert!((cube.signed_volume() - 1.0).abs() < 1e-12);
        assert!((cube.surface_area() - 6.0).abs() < 1e-12);
        assert_eq!(cube.bounds().size(), DVec3::ONE);
    }

    #[test]
    fn unit_cube_is_watertight() {
        let report = unit_cube().topology_report();
        assert_eq!(report.triangles, 12);
        assert_eq!(report.edges, 18, "cube has 12 face diagonals + 6 edges");
        assert_eq!(report.open_edges, 0);
        assert_eq!(report.non_manifold_edges, 0);
        assert_eq!(report.inconsistently_oriented_edges, 0);
        assert_eq!(report.degenerate_triangles, 0);
        assert!(report.is_watertight());
    }

    #[test]
    fn single_triangle_has_three_open_edges() {
        let mesh = Mesh::new(vec![DVec3::ZERO, DVec3::X, DVec3::Y], vec![[0, 1, 2]]).unwrap();
        let report = mesh.topology_report();
        assert_eq!(report.open_edges, 3);
        assert!(!report.is_watertight());
        assert!(mesh.require_watertight().is_err());
    }

    #[test]
    fn three_triangles_on_one_edge_are_non_manifold() {
        let positions = vec![
            DVec3::ZERO,
            DVec3::X,
            DVec3::Y,
            -DVec3::Y,
            DVec3::Z,
            -DVec3::Z,
        ];
        let mesh = Mesh::new(positions, vec![[0, 1, 2], [1, 0, 3], [0, 1, 4]]).unwrap();
        let report = mesh.topology_report();
        assert_eq!(report.non_manifold_edges, 1);
        assert!(!report.is_manifold_oriented());
    }

    #[test]
    fn same_winding_on_a_shared_edge_counts_as_inconsistent() {
        // Two triangles sharing edge (1, 2) and traversing it in the same
        // direction, i.e. one of them is flipped relative to its neighbour.
        let positions = vec![DVec3::ZERO, DVec3::X, DVec3::new(1.0, 1.0, 0.0), DVec3::Y];
        let mesh = Mesh::new(positions, vec![[0, 1, 2], [1, 2, 3]]).unwrap();
        let report = mesh.topology_report();
        assert_eq!(report.inconsistently_oriented_edges, 1);
        assert!(!report.is_manifold_oriented());
        assert!(!report.is_watertight());
    }

    #[test]
    fn opposite_winding_on_a_shared_edge_is_consistent() {
        // The same two triangles, but the second one wound the other way:
        // edge (1, 2) is now used once in each direction.
        let positions = vec![DVec3::ZERO, DVec3::X, DVec3::new(1.0, 1.0, 0.0), DVec3::Y];
        let mesh = Mesh::new(positions, vec![[0, 1, 2], [1, 3, 2]]).unwrap();
        let report = mesh.topology_report();
        assert_eq!(report.inconsistently_oriented_edges, 0);
        assert_eq!(report.open_edges, 4);
        assert!(report.is_manifold_oriented());
        assert!(!report.is_watertight(), "a flat quad is not closed");
    }

    #[test]
    fn degenerate_triangles_are_counted() {
        let positions = vec![DVec3::ZERO, DVec3::X, DVec3::new(2.0, 0.0, 0.0)];
        let mesh = Mesh::new(positions, vec![[0, 1, 2], [0, 0, 1]]).unwrap();
        let report = mesh.topology_report();
        assert_eq!(report.degenerate_triangles, 2);
    }

    #[test]
    fn inverted_cube_reports_negative_volume() {
        let mut cube = unit_cube();
        for tri in &mut cube.triangles {
            tri.swap(1, 2);
        }
        assert!(cube.signed_volume() < 0.0);
        assert_eq!(cube.topology_report().inconsistently_oriented_edges, 0);
    }

    #[test]
    fn construction_rejects_out_of_range_indices() {
        let error = Mesh::new(vec![DVec3::ZERO], vec![[0, 1, 2]]).unwrap_err();
        assert!(matches!(error, GbError::InvalidMesh(_)));
    }

    #[test]
    fn construction_rejects_non_finite_coordinates() {
        let error = Mesh::new(vec![DVec3::new(f64::NAN, 0.0, 0.0)], vec![]).unwrap_err();
        assert!(matches!(error, GbError::InvalidMesh(_)));
    }

    #[test]
    fn shading_a_cube_keeps_its_edges_sharp() {
        let cube = unit_cube();
        let shaded = cube.shaded(30.0);

        // Six flat faces, four corners each.
        assert_eq!(shaded.positions.len(), 24);
        assert_eq!(shaded.indices.len(), cube.triangle_count() * 3);

        for normal in &shaded.normals {
            assert!((normal.length() - 1.0).abs() < 1e-12);
            // A cube face normal is axis aligned: exactly one non-zero component.
            let non_zero = [normal.x, normal.y, normal.z]
                .iter()
                .filter(|component| component.abs() > 1e-9)
                .count();
            assert_eq!(non_zero, 1, "cube normal {normal:?} is not axis aligned");
        }
    }

    #[test]
    fn shading_with_a_wide_crease_smooths_everything() {
        let cube = unit_cube();
        let shaded = cube.shaded(180.0);
        assert_eq!(
            shaded.positions.len(),
            8,
            "with a 180 degree crease every corner is shared"
        );
    }

    #[test]
    fn transform_bakes_placement_without_changing_volume() {
        let cube = unit_cube();
        let moved = cube.transformed(DMat4::from_translation(DVec3::new(0.0, 0.0, 25.0)));

        assert!((moved.bounds().center().z - 25.5).abs() < 1e-12);
        assert!((moved.signed_volume() - 1.0).abs() < 1e-12);
        assert!(moved.is_watertight());
    }

    #[test]
    fn transform_applies_rotation_and_scale() {
        let cube = unit_cube();
        let scaled = cube.transformed(DMat4::from_scale(DVec3::splat(2.0)));

        assert!((scaled.signed_volume() - 8.0).abs() < 1e-12);
        assert!(scaled.is_watertight());
    }

    #[test]
    fn cube_vertex_normals_point_along_the_corner_diagonals() {
        let cube = unit_cube();
        let normals = cube.vertex_normals();
        assert_eq!(normals.len(), 8);

        // The outward direction of a cube corner is measured from the cube
        // centre, not from the origin, which is itself a corner in this fixture.
        let centre = cube.bounds().center();

        for (position, normal) in cube.positions().iter().zip(&normals) {
            assert!(
                (normal.length() - 1.0).abs() < 1e-12,
                "normal at {position:?} is not unit length: {normal:?}"
            );
            let outward = (*position - centre).normalize();
            assert!(
                outward.dot(*normal) > 0.99,
                "normal {normal:?} does not point outwards at {position:?}"
            );
        }
    }

    #[test]
    fn isolated_degenerate_triangle_yields_zero_normals() {
        let mesh = Mesh::new(
            vec![DVec3::ZERO, DVec3::X, DVec3::new(2.0, 0.0, 0.0)],
            vec![[0, 1, 2]],
        )
        .unwrap();
        assert!(mesh.vertex_normals().iter().all(|n| *n == DVec3::ZERO));
    }

    #[test]
    fn triangle_normal_of_a_degenerate_triangle_is_none() {
        let mesh = Mesh::new(
            vec![DVec3::ZERO, DVec3::X, DVec3::new(2.0, 0.0, 0.0)],
            vec![[0, 1, 2]],
        )
        .unwrap();
        assert!(mesh.triangle_normal(0).is_none());
    }

    #[test]
    fn cube_face_normals_point_outwards() {
        let cube = unit_cube();
        // Triangle 0 is the -Z face.
        let normal = cube.triangle_normal(0).unwrap();
        assert!((normal - (-DVec3::Z)).length() < 1e-12);
        // Triangle 2 is the +Z face.
        let normal = cube.triangle_normal(2).unwrap();
        assert!((normal - DVec3::Z).length() < 1e-12);
    }
}
