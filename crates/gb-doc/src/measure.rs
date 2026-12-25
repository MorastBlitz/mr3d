//! Picking points to measure between.
//!
//! A ray from the eye hits a surface; the hit then jumps to a nearby corner or
//! sharp edge, so two clicks give the size of a part and not of a guess.

use std::collections::HashMap;

use gb_core::{DVec3, Mesh};

/// Edges where the surface bends by more than this are worth snapping to.
const SHARP_DEGREES: f64 = 15.0;

/// Distance along the ray to the triangle, if it is hit from either side.
fn hit(origin: DVec3, direction: DVec3, [a, b, c]: [DVec3; 3]) -> Option<f64> {
    let (ab, ac) = (b - a, c - a);
    let p = direction.cross(ac);
    let determinant = ab.dot(p);
    if determinant.abs() < 1e-12 {
        return None;
    }
    let from_a = origin - a;
    let u = from_a.dot(p) / determinant;
    let q = from_a.cross(ab);
    let v = direction.dot(q) / determinant;
    let distance = ac.dot(q) / determinant;
    (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9 && distance > 0.0).then_some(distance)
}

fn closest_on_segment(point: DVec3, start: DVec3, end: DVec3) -> DVec3 {
    let along = end - start;
    let t = (point - start).dot(along) / along.length_squared().max(1e-18);
    start + along * t.clamp(0.0, 1.0)
}

/// The edges of a mesh that look like edges: where the faces on both sides
/// point in clearly different directions, or where there is only one face.
fn sharp_edges(mesh: &Mesh) -> Vec<(DVec3, DVec3)> {
    let mut faces: HashMap<(u32, u32), Vec<DVec3>> = HashMap::new();
    for (index, [a, b, c]) in mesh.triangles().iter().enumerate() {
        let Some(normal) = mesh.triangle_normal(index) else {
            continue;
        };
        for (from, to) in [(a, b), (b, c), (c, a)] {
            faces
                .entry((*from.min(to), *from.max(to)))
                .or_default()
                .push(normal);
        }
    }
    let flat = SHARP_DEGREES.to_radians().cos();
    let positions = mesh.positions();
    faces
        .into_iter()
        .filter(|(_, normals)| {
            normals.len() < 2 || normals.iter().any(|normal| normal.dot(normals[0]) < flat)
        })
        .map(|((a, b), _)| (positions[a as usize], positions[b as usize]))
        .collect()
}

/// The point to measure from when the user clicks along a ray.
///
/// `meshes` are in world space. `reach` says how many millimetres a snap may
/// jump at a given point, so it can stay a fixed distance on screen.
pub fn pick_point(
    meshes: &[Mesh],
    origin: DVec3,
    direction: DVec3,
    reach: impl Fn(DVec3) -> f64,
) -> Option<DVec3> {
    let (distance, mesh) = meshes
        .iter()
        .flat_map(|mesh| {
            (0..mesh.triangle_count()).filter_map(move |index| {
                hit(origin, direction, mesh.triangle_vertices(index))
                    .map(|distance| (distance, mesh))
            })
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    let point = origin + direction * distance;
    let reach = reach(point);

    let nearest = |candidates: &mut dyn Iterator<Item = DVec3>| {
        candidates
            .map(|candidate| (candidate.distance(point), candidate))
            .filter(|(distance, _)| *distance <= reach)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, candidate)| candidate)
    };
    let edges = sharp_edges(mesh);
    // Corners first: every corner also lies on an edge, a little closer.
    nearest(&mut edges.iter().flat_map(|(a, b)| [*a, *b]))
        .or_else(|| {
            nearest(
                &mut edges
                    .iter()
                    .map(|(a, b)| closest_on_segment(point, *a, *b)),
            )
        })
        .or(Some(point))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gb_kernel::cube;

    fn pick(x: f64, y: f64) -> Option<DVec3> {
        // A 10 mm cube seen from above; snapping reaches 1 mm.
        let mesh = cube(DVec3::splat(10.0));
        pick_point(
            &[mesh],
            DVec3::new(x, y, 50.0),
            DVec3::new(0.0, 0.0, -1.0),
            |_| 1.0,
        )
    }

    fn near(found: Option<DVec3>, x: f64, y: f64, z: f64) {
        let found = found.expect("hit");
        assert!((found - DVec3::new(x, y, z)).length() < 1e-9, "{found}");
    }

    #[test]
    fn the_nearest_surface_is_hit() {
        near(pick(1.0, 2.0), 1.0, 2.0, 5.0);
        assert!(pick(20.0, 0.0).is_none());
    }

    #[test]
    fn a_click_near_a_corner_takes_the_corner() {
        near(pick(4.6, 4.5), 5.0, 5.0, 5.0);
    }

    #[test]
    fn a_click_near_an_edge_takes_the_edge() {
        near(pick(4.6, 1.0), 5.0, 1.0, 5.0);
    }

    #[test]
    fn the_diagonal_inside_a_face_is_not_an_edge() {
        near(pick(2.0, 2.3), 2.0, 2.3, 5.0);
        near(pick(-2.0, -2.3), -2.0, -2.3, 5.0);
        near(pick(2.0, -2.3), 2.0, -2.3, 5.0);
    }
}
