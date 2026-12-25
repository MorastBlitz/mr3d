//! Snapping: a body dragged close to another one jumps flush against it.
//!
//! Only flat faces take part. The dragged face is turned until it is exactly
//! opposite the resting one, moved until both lie in one plane, and then slid
//! within that plane until the nearest edges line up.

use std::collections::{BTreeSet, HashMap};

use gb_core::{DMat4, DQuat, DVec3, Mesh};

/// How close two faces or edges must be, in millimetres.
pub const DISTANCE: f64 = 3.0;
/// How far from opposite two faces may be and still be turned flush, in degrees.
const ANGLE_DEGREES: f64 = 10.0;
/// Neighbouring triangles closer than this belong to one face, in degrees.
const PLANAR_DEGREES: f64 = 0.5;
/// A face must end in an edge at least this sharp; otherwise it is only one
/// facet of a curved surface.
const EDGE_DEGREES: f64 = 15.0;

/// One flat face in world space.
#[derive(Clone, Debug)]
pub struct Face {
    pub normal: DVec3,
    pub points: Vec<DVec3>,
    /// Direction of the longest outline edge; what gets lined up.
    pub edge: DVec3,
}

impl Face {
    fn centre(&self) -> DVec3 {
        let (min, max) = self
            .points
            .iter()
            .fold((DVec3::MAX, DVec3::MIN), |(min, max), point| {
                (min.min(*point), max.max(*point))
            });
        (min + max) * 0.5
    }

    pub fn transformed(&self, matrix: DMat4) -> Face {
        let points: Vec<DVec3> = self
            .points
            .iter()
            .map(|point| matrix.transform_point3(*point))
            .collect();
        let normal = matrix
            .inverse()
            .transpose()
            .transform_vector3(self.normal)
            .normalize_or_zero();
        let edge = matrix.transform_vector3(self.edge).normalize_or_zero();
        Face {
            normal,
            points,
            edge,
        }
    }

    /// Lowest and highest position of the face along a direction.
    fn span(&self, axis: DVec3) -> (f64, f64) {
        self.points
            .iter()
            .map(|point| point.dot(axis))
            .fold((f64::MAX, f64::MIN), |(low, high), at| {
                (low.min(at), high.max(at))
            })
    }
}

/// The flat faces of a mesh whose vertices are shared between triangles.
pub fn flat_faces(mesh: &Mesh) -> Vec<Face> {
    let triangles = mesh.triangles();
    let normals: Vec<Option<DVec3>> = (0..triangles.len())
        .map(|index| mesh.triangle_normal(index))
        .collect();

    // Which triangles meet at each edge.
    let key = |a: u32, b: u32| (a.min(b), a.max(b));
    let mut edges: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (index, [a, b, c]) in triangles.iter().enumerate() {
        for edge in [key(*a, *b), key(*b, *c), key(*c, *a)] {
            edges.entry(edge).or_default().push(index);
        }
    }

    let planar = PLANAR_DEGREES.to_radians().cos();
    let sharp = EDGE_DEGREES.to_radians().cos();
    let positions = mesh.positions();
    let mut visited = vec![false; triangles.len()];
    let mut faces = Vec::new();

    for seed in 0..triangles.len() {
        let Some(normal) = normals[seed] else {
            continue;
        };
        if visited[seed] {
            continue;
        }
        visited[seed] = true;

        let mut pending = vec![seed];
        let mut corners = BTreeSet::new();
        let mut longest = (0.0_f64, DVec3::X);
        let mut curved = false;

        while let Some(index) = pending.pop() {
            let [a, b, c] = triangles[index];
            corners.extend([a, b, c]);
            for (from, to) in [(a, b), (b, c), (c, a)] {
                let mut outline = true;
                for &other in &edges[&key(from, to)] {
                    let Some(next) = normals[other].filter(|_| other != index) else {
                        continue;
                    };
                    let alignment = next.dot(normal);
                    if alignment >= planar {
                        outline = false;
                        if !visited[other] {
                            visited[other] = true;
                            pending.push(other);
                        }
                    } else if alignment > sharp {
                        curved = true;
                    }
                }
                let along = positions[to as usize] - positions[from as usize];
                if outline && along.length() > longest.0 {
                    longest = (along.length(), along.normalize());
                }
            }
        }

        if !curved {
            faces.push(Face {
                normal,
                points: corners
                    .into_iter()
                    .map(|corner| positions[corner as usize])
                    .collect(),
                edge: longest.1,
            });
        }
    }
    faces
}

/// Rotation about a point.
fn turn(rotation: DQuat, pivot: DVec3) -> DMat4 {
    DMat4::from_translation(pivot) * DMat4::from_quat(rotation) * DMat4::from_translation(-pivot)
}

/// What puts one face flush against another, and how far that moves it.
fn fit(moving: &Face, fixed: &Face) -> Option<(f64, DMat4)> {
    let limit = ANGLE_DEGREES.to_radians();
    let normal = fixed.normal;
    if moving.normal.dot(-normal) < limit.cos() {
        return None;
    }

    // Tilt the moving face until it is exactly opposite the fixed one.
    let pivot = moving.centre();
    let tilt = turn(DQuat::from_rotation_arc(moving.normal, -normal), pivot);
    let tilted = moving.transformed(tilt);

    // Then twist it in its plane so the edges run parallel. Rectangles repeat
    // every quarter turn, so the nearest quarter counts.
    let across = normal.cross(fixed.edge);
    let angle = tilted.edge.dot(across).atan2(tilted.edge.dot(fixed.edge));
    let quarter = std::f64::consts::FRAC_PI_2;
    let off = angle - (angle / quarter).round() * quarter;
    let twist = if off.abs() <= limit {
        turn(DQuat::from_axis_angle(normal, -off), pivot)
    } else {
        DMat4::IDENTITY
    };
    let turned = tilted.transformed(twist);

    let gap = (fixed.points[0] - turned.points[0]).dot(normal);
    if gap.abs() > DISTANCE {
        return None;
    }

    // Within the plane, line up the nearest edges in both directions.
    let mut shift = normal * gap;
    for axis in [fixed.edge, across] {
        let (low, high) = turned.span(axis);
        let (fixed_low, fixed_high) = fixed.span(axis);
        // The faces must really be opposite each other. Being merely near is
        // not enough: the top of a thin plate is within reach of the underside
        // of the plate beside it.
        if low >= fixed_high || fixed_low >= high {
            return None;
        }
        let nearest = [
            fixed_low - low,
            fixed_high - high,
            fixed_high - low,
            fixed_low - high,
            (fixed_low + fixed_high - low - high) * 0.5,
        ]
        .into_iter()
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        .filter(|offset| offset.abs() <= DISTANCE);
        shift += axis * nearest.unwrap_or(0.0);
    }

    let score = gap.abs() + off.abs().min(limit);
    Some((score, DMat4::from_translation(shift) * twist * tilt))
}

/// The smallest adjustment that puts one of the `moving` faces against one of
/// the `fixed` faces, if any pair is close enough.
pub fn snap(moving: &[Face], fixed: &[Face]) -> Option<DMat4> {
    moving
        .iter()
        .flat_map(|face| fixed.iter().filter_map(move |other| fit(face, other)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, matrix)| matrix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gb_kernel::{cube, cylinder, sphere};

    fn faces(mesh: &Mesh, transform: DMat4) -> Vec<Face> {
        flat_faces(&mesh.transformed(transform))
    }

    fn at(x: f64, y: f64, z: f64) -> DMat4 {
        DMat4::from_translation(DVec3::new(x, y, z))
    }

    /// The moved cube's centre after snapping.
    fn snapped(moving: DMat4, fixed: DMat4) -> Option<DVec3> {
        let box_mesh = cube(DVec3::splat(10.0));
        snap(&faces(&box_mesh, moving), &faces(&box_mesh, fixed))
            .map(|adjust| (adjust * moving).transform_point3(DVec3::ZERO))
    }

    #[test]
    fn a_cube_has_six_flat_faces() {
        assert_eq!(flat_faces(&cube(DVec3::splat(10.0))).len(), 6);
    }

    #[test]
    fn curved_surfaces_have_no_flat_faces() {
        assert!(flat_faces(&sphere(10.0, 64, 32)).is_empty());
        // Only the two caps of a cylinder, not its 96 side strips.
        assert_eq!(flat_faces(&cylinder(5.0, 10.0, 96)).len(), 2);
    }

    #[test]
    fn a_small_gap_is_closed_and_edges_line_up() {
        // 2 mm apart in x, shifted 1.5 mm in y.
        let centre = snapped(at(12.0, 1.5, 0.0), DMat4::IDENTITY).expect("snaps");
        assert!(
            (centre - DVec3::new(10.0, 0.0, 0.0)).length() < 1e-9,
            "{centre}"
        );
    }

    #[test]
    fn a_slight_overlap_is_pushed_out() {
        let centre = snapped(at(9.0, 0.0, 0.0), DMat4::IDENTITY).expect("snaps");
        assert!(
            (centre - DVec3::new(10.0, 0.0, 0.0)).length() < 1e-9,
            "{centre}"
        );
    }

    #[test]
    fn a_far_edge_is_left_where_it_is() {
        let centre = snapped(at(12.0, 6.0, 0.0), DMat4::IDENTITY).expect("snaps");
        assert!(
            (centre - DVec3::new(10.0, 6.0, 0.0)).length() < 1e-9,
            "{centre}"
        );
    }

    #[test]
    fn a_slightly_tilted_cube_is_turned_flush() {
        let moving = at(12.5, 0.0, 0.0) * DMat4::from_rotation_z(6.0_f64.to_radians());
        let box_mesh = cube(DVec3::splat(10.0));
        let adjust = snap(
            &faces(&box_mesh, moving),
            &faces(&box_mesh, DMat4::IDENTITY),
        )
        .expect("snaps");

        let turned = (adjust * moving).transform_vector3(DVec3::X);
        assert!((turned - DVec3::X).length() < 1e-9, "{turned}");
        let lowest_x = box_mesh.transformed(adjust * moving).bounds().min.x;
        assert!((lowest_x - 5.0).abs() < 1e-9, "{lowest_x}");
    }

    #[test]
    fn distant_or_strongly_turned_cubes_do_not_snap() {
        assert!(snapped(at(14.0, 0.0, 0.0), DMat4::IDENTITY).is_none());
        let turned = at(13.0, 0.0, 0.0) * DMat4::from_rotation_z(0.5);
        assert!(snapped(turned, DMat4::IDENTITY).is_none());
        // Same plane distance, but far off to the side.
        assert!(snapped(at(12.0, 40.0, 0.0), DMat4::IDENTITY).is_none());
    }

    #[test]
    fn stacking_snaps_on_the_top_face() {
        let centre = snapped(at(1.0, -2.0, 11.0), DMat4::IDENTITY).expect("snaps");
        assert!(
            (centre - DVec3::new(0.0, 0.0, 10.0)).length() < 1e-9,
            "{centre}"
        );
    }

    #[test]
    fn a_thin_plate_beside_another_does_not_jump_underneath() {
        let plate = cube(DVec3::new(10.0, 10.0, 2.0));
        let moving = at(12.5, 0.0, 0.0);
        let adjust = snap(&faces(&plate, moving), &faces(&plate, DMat4::IDENTITY))
            .expect("snaps to the side");

        let centre = (adjust * moving).transform_point3(DVec3::ZERO);
        assert!(
            (centre - DVec3::new(10.0, 0.0, 0.0)).length() < 1e-9,
            "{centre}"
        );
    }
}
