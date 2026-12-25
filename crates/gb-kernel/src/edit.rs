//! The editing operators: combine, split, simplify, smooth, hollow, extrude.
//!
//! All take meshes in world space and return new ones.

use std::collections::HashMap;

use gb_core::{DVec3, GbError, Mesh, Progress, Result};
use gb_manifold::Solid;

use crate::csg::{Operation, apply};
use crate::distance::Surface;

/// Finest grid, in cells along the longest side, that hollowing samples.
const HOLLOW_CELLS_MAX: f64 = 200.0;
/// Coarsest grid it uses, however thick the wall.
const HOLLOW_CELLS_MIN: f64 = 80.0;
/// Edges sharper than this stay sharp when edges are kept.
const KEEP_DEGREES: f64 = 40.0;
/// Smoothing subdivides until edges are this fraction of the diagonal.
const SMOOTH_DETAIL: f64 = 40.0;
const SMOOTH_TRIANGLES_MAX: usize = 100_000;

/// Union, intersection, or the others taken away from the first.
pub fn combine(operation: Operation, meshes: &[Mesh], progress: &Progress) -> Result<Mesh> {
    let [first, rest @ ..] = meshes else {
        return Err(GbError::InvalidMesh("nothing to combine".to_owned()));
    };
    if rest.is_empty() {
        return Err(GbError::InvalidMesh(
            "combining needs two bodies".to_owned(),
        ));
    }
    let mut result = first.clone();
    for mesh in rest {
        // Nothing left: more subtracting or intersecting cannot add to it.
        if result.is_empty() {
            break;
        }
        result = apply(operation, &result, mesh, progress)?;
    }
    Ok(result)
}

/// Cuts along the plane `normal · p = offset`; returns the part the normal
/// points to and the other one. Either may be empty.
pub fn split(mesh: &Mesh, normal: DVec3, offset: f64) -> Result<(Mesh, Mesh)> {
    mesh.require_watertight()?;
    let solid = Solid::from_mesh(mesh)?;
    let normal = normal.normalize();
    let above = solid.trim_by_plane(normal, offset)?.to_mesh()?;
    let below = solid.trim_by_plane(-normal, -offset)?.to_mesh()?;
    Ok((above, below))
}

/// Fewer triangles; the surface moves by at most `tolerance` millimetres.
pub fn simplify(mesh: &Mesh, tolerance: f64) -> Result<Mesh> {
    mesh.require_watertight()?;
    Solid::from_mesh(mesh)?.simplify(tolerance)?.to_mesh()
}

/// Fills everything between the ground and the cross section at `height`;
/// above that height the body stays as it is.
pub fn extrude_down(mesh: &Mesh, height: f64) -> Result<Mesh> {
    mesh.require_watertight()?;
    let bounds = mesh.bounds();
    let margin = 1e-3;
    if bounds.max.z <= 2.0 * margin {
        return Err(GbError::OperationFailed(
            "the body lies below the ground".to_owned(),
        ));
    }
    let height = height
        .max(bounds.min.z + margin)
        .min(bounds.max.z - margin)
        .max(margin);
    let solid = Solid::from_mesh(mesh)?;
    let foot = solid.section_prism(height, height)?;
    let top = solid.trim_by_plane(DVec3::Z, height)?;
    Solid::union(&foot, &top)?.to_mesh()
}

/// Turns a solid into a closed wall at least `wall` millimetres thick.
pub fn hollow(mesh: &Mesh, wall: f64, progress: &Progress) -> Result<Mesh> {
    mesh.require_watertight()?;
    let bounds = mesh.bounds();
    let size = bounds.size();
    if wall <= 0.0 {
        return Err(GbError::OperationFailed(
            "the wall needs a thickness".to_owned(),
        ));
    }
    let no_room = || GbError::OperationFailed("too thin to hollow with this wall".to_owned());
    if size.min_element() <= 2.0 * wall {
        return Err(no_room());
    }

    let longest = size.max_element();
    let edge = wall
        .min(longest / HOLLOW_CELLS_MIN)
        .max(longest / HOLLOW_CELLS_MAX);
    let surface = Surface::new(mesh);
    // Positive inside the body and growing with the distance to its skin.
    let depth = |point: DVec3| {
        let distance = surface.distance(point);
        if surface.contains(point) {
            distance
        } else {
            -distance
        }
    };
    progress.check()?;
    // The grid leaves many tiny triangles on flat stretches; dropping those
    // that change nothing by more than a fraction of a cell costs no accuracy.
    let core =
        Solid::level_set(&depth, bounds.min, bounds.max, edge, wall)?.simplify(edge * 0.1)?;
    progress.check()?;
    if core.triangle_count() == 0 {
        return Err(no_room());
    }
    Solid::difference(&Solid::from_mesh(mesh)?, &core)?.to_mesh()
}

/// Splits every triangle into four, sharing the new vertices.
fn subdivide(positions: &mut Vec<DVec3>, triangles: &mut Vec<[u32; 3]>) {
    let mut midpoints: HashMap<(u32, u32), u32> = HashMap::new();
    let mut middle = |a: u32, b: u32, positions: &mut Vec<DVec3>| {
        *midpoints.entry((a.min(b), a.max(b))).or_insert_with(|| {
            positions.push((positions[a as usize] + positions[b as usize]) * 0.5);
            (positions.len() - 1) as u32
        })
    };
    let mut finer = Vec::with_capacity(triangles.len() * 4);
    for &[a, b, c] in triangles.iter() {
        let ab = middle(a, b, positions);
        let bc = middle(b, c, positions);
        let ca = middle(c, a, positions);
        finer.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
    }
    *triangles = finer;
}

/// Vertices on an edge that is to be kept.
fn sharp_vertices(mesh: &Mesh) -> Vec<bool> {
    let mut normals: HashMap<(u32, u32), DVec3> = HashMap::new();
    let mut sharp = vec![false; mesh.vertex_count()];
    let limit = KEEP_DEGREES.to_radians().cos();
    for (index, [a, b, c]) in mesh.triangles().iter().enumerate() {
        let Some(normal) = mesh.triangle_normal(index) else {
            continue;
        };
        for (from, to) in [(*a, *b), (*b, *c), (*c, *a)] {
            let key = (from.min(to), from.max(to));
            match normals.get(&key) {
                Some(other) if other.dot(normal) < limit => {
                    sharp[from as usize] = true;
                    sharp[to as usize] = true;
                }
                Some(_) => {}
                None => {
                    normals.insert(key, normal);
                }
            }
        }
    }
    sharp
}

/// Rounds off bumps and corners. `strength` runs from 0 to 1.
pub fn smooth(mesh: &Mesh, strength: f64, keep_edges: bool) -> Result<Mesh> {
    let mut positions = mesh.positions().to_vec();
    let mut triangles = mesh.triangles().to_vec();

    // A cube of twelve triangles has nothing to round until it is finer.
    let target = mesh.bounds().size().length() / SMOOTH_DETAIL;
    loop {
        let longest = triangles
            .iter()
            .flat_map(|[a, b, c]| [(a, b), (b, c), (c, a)])
            .map(|(a, b)| positions[*a as usize].distance(positions[*b as usize]))
            .fold(0.0, f64::max);
        if longest <= target || triangles.len() * 4 > SMOOTH_TRIANGLES_MAX {
            break;
        }
        subdivide(&mut positions, &mut triangles);
    }

    let fine = Mesh::new(positions.clone(), triangles.clone())?;
    let pinned = if keep_edges {
        sharp_vertices(&fine)
    } else {
        vec![false; positions.len()]
    };
    let mut neighbours: Vec<Vec<u32>> = vec![Vec::new(); positions.len()];
    for [a, b, c] in &triangles {
        // In a closed mesh every edge appears once in each direction.
        for (from, to) in [(a, b), (b, c), (c, a)] {
            neighbours[*from as usize].push(*to);
        }
    }

    let rounds = 2 + (strength.clamp(0.0, 1.0) * 30.0).round() as usize;
    for _ in 0..rounds {
        // A step toward the neighbours and a smaller one back, which keeps the
        // body from shrinking away.
        for factor in [0.6, -0.2] {
            let before = positions.clone();
            for (index, around) in neighbours.iter().enumerate() {
                if pinned[index] || around.is_empty() {
                    continue;
                }
                let average = around
                    .iter()
                    .map(|&other| before[other as usize])
                    .sum::<DVec3>()
                    / around.len() as f64;
                positions[index] = before[index].lerp(average, factor);
            }
        }
    }
    Mesh::new(positions, triangles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::{cube, sphere};

    fn silent() -> Progress {
        Progress::silent()
    }

    fn moved(mesh: &Mesh, x: f64, y: f64, z: f64) -> Mesh {
        mesh.transformed(gb_core::DMat4::from_translation(DVec3::new(x, y, z)))
    }

    fn volume(mesh: &Mesh) -> f64 {
        assert!(mesh.is_watertight(), "{:?}", mesh.topology_report());
        mesh.signed_volume()
    }

    fn near(found: f64, wanted: f64, tolerance: f64) {
        assert!((found - wanted).abs() <= tolerance, "{found} != {wanted}");
    }

    #[test]
    fn many_bodies_combine() {
        let ten = cube(DVec3::splat(10.0));
        let row = [
            ten.clone(),
            moved(&ten, 5.0, 0.0, 0.0),
            moved(&ten, 10.0, 0.0, 0.0),
        ];
        let all = combine(Operation::Union, &row, &silent()).expect("union");
        near(volume(&all), 2000.0, 1e-6);

        // The others are taken away from the first.
        let rest = combine(
            Operation::Difference,
            &[
                ten.clone(),
                moved(&ten, 8.0, 0.0, 0.0),
                moved(&ten, -8.0, 0.0, 0.0),
            ],
            &silent(),
        )
        .expect("difference");
        near(volume(&rest), 600.0, 1e-6);

        let none = combine(Operation::Intersection, &row, &silent()).expect("intersection");
        assert!(none.is_empty());
        assert!(combine(Operation::Union, &row[..1], &silent()).is_err());
    }

    #[test]
    fn splitting_gives_both_sides_of_the_plane() {
        let ten = cube(DVec3::splat(10.0));
        let (above, below) = split(&ten, DVec3::Z, 2.0).expect("split");
        near(volume(&above), 300.0, 1e-6);
        near(volume(&below), 700.0, 1e-6);

        let (above, below) = split(&ten, DVec3::Z, 50.0).expect("split beside");
        assert!(above.is_empty());
        near(volume(&below), 1000.0, 1e-6);
    }

    #[test]
    fn simplifying_drops_triangles_but_keeps_the_shape() {
        let ball = sphere(20.0, 96, 48);
        let rough = simplify(&ball, 0.5).expect("simplify");
        assert!(rough.triangle_count() < ball.triangle_count() / 2);
        near(
            volume(&rough),
            ball.signed_volume(),
            ball.signed_volume() * 0.08,
        );
    }

    #[test]
    fn extruding_down_fills_the_space_under_a_floating_cube() {
        let floating = moved(&cube(DVec3::splat(10.0)), 0.0, 0.0, 25.0);
        let tower = extrude_down(&floating, 21.0).expect("extrude");
        near(volume(&tower), 10.0 * 10.0 * 30.0, 1e-3);
        near(tower.bounds().min.z, 0.0, 1e-9);
        near(tower.bounds().max.z, 30.0, 1e-9);
    }

    #[test]
    fn extruding_needs_something_above_the_ground() {
        let buried = moved(&cube(DVec3::splat(10.0)), 0.0, 0.0, -25.0);
        assert!(extrude_down(&buried, 0.0).is_err());
    }

    #[test]
    fn hollowing_leaves_a_closed_wall() {
        let block = cube(DVec3::splat(20.0));
        let shell = hollow(&block, 2.0, &silent()).expect("hollow");
        // 20³ − 16³ = 3904; the inner corners may be slightly rounded.
        near(volume(&shell), 3904.0, 200.0);
        near(shell.bounds().max.x, 10.0, 1e-9);
        // The sampling grid must not show up as a flood of triangles.
        assert!(shell.triangle_count() < 5_000, "{}", shell.triangle_count());
        assert!(hollow(&block, 12.0, &silent()).is_err(), "no room inside");
        assert!(hollow(&block, 0.0, &silent()).is_err());
    }

    #[test]
    fn smoothing_rounds_a_cube_and_keeps_it_closed() {
        let block = cube(DVec3::splat(20.0));
        let soft = smooth(&block, 0.5, false).expect("smooth");
        assert!(volume(&soft) < 8000.0 - 50.0);
        assert!(volume(&soft) > 4000.0, "it must not collapse");

        // With the edges kept, flat faces have nothing to smooth.
        let kept = smooth(&block, 0.5, true).expect("smooth");
        near(volume(&kept), 8000.0, 1e-6);
    }
}
