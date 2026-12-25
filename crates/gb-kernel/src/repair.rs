//! Repair of imperfect meshes.
//!
//! Imported STL and OBJ files are frequently not closed: a face is missing, a
//! scanner left a seam, an exporter flipped a triangle. Every other operation in
//! this crate assumes a closed, consistently wound, manifold solid, so the repair
//! step exists to get an imported mesh into that state.
//!
//! Only what can be done without guessing is done here. Winding is made
//! consistent by walking the triangle adjacency and the result is oriented
//! outwards by its own volume; holes are found as directed boundary loops and
//! triangulated. Nothing is moved, smoothed or invented. A mesh whose edges are
//! shared by three or more triangles cannot be resolved without a decision the
//! user has to make, so such a mesh is refused instead of being patched into
//! something that only looks closed.

use std::collections::{HashMap, HashSet, VecDeque};

use gb_core::{DVec2, DVec3, GbError, Mesh, Result};

/// Makes every face agree with its neighbours about which side is outside.
///
/// Two triangles that share an edge are consistent when they traverse that edge
/// in opposite directions. The surface is walked shell by shell, flipping what
/// disagrees, and each shell is then oriented outwards by its own signed volume.
/// A shell that encloses nothing (a flat patch) keeps the orientation the walk
/// gave it, because volume cannot decide for it.
///
/// A non-orientable surface such as a Möbius strip cannot be unified at all; its
/// remaining mismatch is simply reported by the caller's topology check.
pub fn unify_normals(mesh: &Mesh) -> Result<Mesh> {
    let report = mesh.topology_report();
    if report.non_manifold_edges > 0 {
        return Err(GbError::OperationFailed(format!(
            "alignment needs a manifold surface, but {} edges are shared by three or more triangles",
            report.non_manifold_edges
        )));
    }

    let triangle_count = mesh.triangle_count();
    if triangle_count == 0 {
        return Ok(mesh.clone());
    }

    // Undirected edge to the triangles that use it, with the direction each used.
    let mut edges: HashMap<(u32, u32), Vec<(usize, bool)>> = HashMap::new();
    for (index, triangle) in mesh.triangles().iter().enumerate() {
        for (from, to) in directed_edges(triangle) {
            let key = (from.min(to), from.max(to));
            edges.entry(key).or_default().push((index, from == key.0));
        }
    }

    let mut flip = vec![false; triangle_count];
    let mut visited = vec![false; triangle_count];
    let mut shells: Vec<Vec<usize>> = Vec::new();

    for start in 0..triangle_count {
        if visited[start] {
            continue;
        }

        let mut shell = Vec::new();
        let mut queue = VecDeque::from([start]);
        visited[start] = true;

        while let Some(current) = queue.pop_front() {
            shell.push(current);

            for (from, to) in directed_edges(&mesh.triangles()[current]) {
                let key = (from.min(to), from.max(to));
                let Some(users) = edges.get(&key) else {
                    continue;
                };
                if users.len() != 2 {
                    continue;
                }

                // Where this triangle sends the edge after its own flip.
                let forward = (from == key.0) != flip[current];

                for &(neighbour, neighbour_forward) in users {
                    if neighbour == current || visited[neighbour] {
                        continue;
                    }
                    // Same effective direction means the neighbour opposes us.
                    let must_flip = neighbour_forward == forward;
                    visited[neighbour] = true;
                    flip[neighbour] = must_flip;
                    queue.push_back(neighbour);
                }
            }
        }

        shells.push(shell);
    }

    // A closed shell's own volume says which side is outside.
    for shell in &shells {
        let mut volume = 0.0;
        for &index in shell {
            volume += triangle_volume(mesh, index, flip[index]);
        }
        if volume < 0.0 {
            for &index in shell {
                flip[index] = !flip[index];
            }
        }
    }

    let mut triangles = mesh.triangles().to_vec();
    for (index, flipped) in flip.iter().enumerate() {
        if *flipped {
            triangles[index].swap(1, 2);
        }
    }

    Mesh::new(mesh.positions().to_vec(), triangles)
}

/// One triangle's contribution to the enclosed volume, honouring its flip.
fn triangle_volume(mesh: &Mesh, index: usize, flipped: bool) -> f64 {
    let [a, b, c] = mesh.triangle_vertices(index);
    let (b, c) = if flipped { (c, b) } else { (b, c) };
    a.dot(b.cross(c)) / 6.0
}

/// Finds the boundary loops of an open mesh.
///
/// Each loop lists vertex indices in the order that closes the surface: a
/// triangle using `loop[i], loop[i + 1], loop[i + 2]` continues the winding of
/// the existing faces instead of opposing it.
///
/// A loop is only as trustworthy as the surface around it; on a non-manifold
/// mesh a vertex can belong to several loops, and the walk then closes the first
/// one it finds.
pub fn boundary_loops(mesh: &Mesh) -> Vec<Vec<u32>> {
    // Count undirected edges, remembering how often each direction was used.
    let mut uses: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
    for triangle in mesh.triangles() {
        for (from, to) in directed_edges(triangle) {
            let entry = uses.entry((from.min(to), from.max(to))).or_insert((0, 0));
            if from == from.min(to) {
                entry.0 += 1;
            } else {
                entry.1 += 1;
            }
        }
    }

    // A boundary edge is used exactly once. Its direction in that triangle is
    // the direction the *surface* runs, so the fill has to run the other way.
    let mut next: HashMap<u32, u32> = HashMap::new();
    for triangle in mesh.triangles() {
        for (from, to) in directed_edges(triangle) {
            let (forward, backward) = uses[&(from.min(to), from.max(to))];
            if forward + backward == 1 {
                next.insert(to, from);
            }
        }
    }

    // Sorted starts keep the result reproducible; hash-map order is not.
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();

    let mut visited: HashSet<u32> = HashSet::new();
    let mut loops = Vec::new();

    for start in starts {
        if visited.contains(&start) {
            continue;
        }

        let mut loop_vertices = Vec::new();
        let mut current = start;
        loop {
            if !visited.insert(current) {
                break;
            }
            loop_vertices.push(current);

            let Some(&following) = next.get(&current) else {
                break;
            };
            current = following;
            if current == start {
                break;
            }
        }

        if loop_vertices.len() >= 3 {
            loops.push(loop_vertices);
        }
    }

    loops
}

/// Closes every hole without touching the existing geometry.
///
/// Returns the input unchanged when there is nothing to fill. A mesh with
/// non-manifold edges is refused, because its boundaries cannot be resolved
/// without a decision this function is not allowed to make.
pub fn fill_holes(mesh: &Mesh) -> Result<Mesh> {
    let report = mesh.topology_report();
    if report.non_manifold_edges > 0 {
        return Err(GbError::OperationFailed(format!(
            "repair needs a manifold surface, but {} edges are shared by three or more triangles",
            report.non_manifold_edges
        )));
    }

    let loops = boundary_loops(mesh);
    if loops.is_empty() {
        return Ok(mesh.clone());
    }

    let positions = mesh.positions().to_vec();
    let mut triangles = mesh.triangles().to_vec();

    for loop_vertices in &loops {
        let points: Vec<DVec3> = loop_vertices
            .iter()
            .map(|&vertex| positions[vertex as usize])
            .collect();

        // A loop that projects to nothing (all points collinear) cannot be
        // triangulated; leaving it open is more honest than emitting garbage.
        let Some(added) = triangulate_loop(&points) else {
            continue;
        };

        for [a, b, c] in added {
            triangles.push([
                loop_vertices[a as usize],
                loop_vertices[b as usize],
                loop_vertices[c as usize],
            ]);
        }
    }

    Mesh::new(positions, triangles)
}

fn directed_edges(triangle: &[u32; 3]) -> [(u32, u32); 3] {
    [
        (triangle[0], triangle[1]),
        (triangle[1], triangle[2]),
        (triangle[2], triangle[0]),
    ]
}

/// Area-weighted normal of a polygon, following its winding.
fn newell(points: &[DVec3]) -> DVec3 {
    let mut normal = DVec3::ZERO;
    for index in 0..points.len() {
        normal += points[index].cross(points[(index + 1) % points.len()]);
    }
    normal
}

/// Triangulates one closed loop, returning indices into that loop.
fn triangulate_loop(points: &[DVec3]) -> Option<Vec<[u32; 3]>> {
    if points.len() < 3 {
        return None;
    }

    let normal = newell(points);
    let length = normal.length();
    if length < 1e-12 {
        return None;
    }
    let normal = normal / length;

    // A basis with `u × v = normal`, so counter-clockwise in the projection is
    // the loop's own winding and the new triangles face outwards.
    let helper = if normal.x.abs() < 0.9 {
        DVec3::X
    } else {
        DVec3::Y
    };
    let u = helper.cross(normal).normalize();
    let v = normal.cross(u);

    let projected: Vec<DVec2> = points
        .iter()
        .map(|point| DVec2::new(point.dot(u), point.dot(v)))
        .collect();

    Some(ear_clip(&projected))
}

/// Ear clipping for a simple polygon wound counter-clockwise.
fn ear_clip(polygon: &[DVec2]) -> Vec<[u32; 3]> {
    let mut remaining: Vec<usize> = (0..polygon.len()).collect();
    let mut triangles = Vec::with_capacity(polygon.len().saturating_sub(2));

    while remaining.len() > 3 {
        let mut clipped = None;

        for slot in 0..remaining.len() {
            let previous = remaining[(slot + remaining.len() - 1) % remaining.len()];
            let current = remaining[slot];
            let next = remaining[(slot + 1) % remaining.len()];

            if is_ear(polygon, &remaining, previous, current, next) {
                clipped = Some((slot, [previous as u32, current as u32, next as u32]));
                break;
            }
        }

        let Some((slot, triangle)) = clipped else {
            break;
        };
        triangles.push(triangle);
        remaining.remove(slot);
    }

    if remaining.len() == 3 {
        triangles.push([
            remaining[0] as u32,
            remaining[1] as u32,
            remaining[2] as u32,
        ]);
    } else if remaining.len() > 3 {
        // No ear was found, which means the polygon self-intersects or is
        // degenerate. A fan still closes the boundary, so the solid becomes
        // usable even though the patch itself may be ugly.
        for slot in 1..remaining.len() - 1 {
            triangles.push([
                remaining[0] as u32,
                remaining[slot] as u32,
                remaining[slot + 1] as u32,
            ]);
        }
    }

    triangles
}

fn is_ear(
    polygon: &[DVec2],
    remaining: &[usize],
    previous: usize,
    current: usize,
    next: usize,
) -> bool {
    let a = polygon[previous];
    let b = polygon[current];
    let c = polygon[next];

    // Reflex or collinear corners cannot be ears.
    if cross(b - a, c - b) <= 0.0 {
        return false;
    }

    remaining
        .iter()
        .copied()
        .filter(|&vertex| vertex != previous && vertex != current && vertex != next)
        .all(|vertex| !point_in_triangle(polygon[vertex], a, b, c))
}

fn cross(a: DVec2, b: DVec2) -> f64 {
    a.x * b.y - a.y * b.x
}

fn point_in_triangle(point: DVec2, a: DVec2, b: DVec2, c: DVec2) -> bool {
    let first = cross(b - a, point - a);
    let second = cross(c - b, point - b);
    let third = cross(a - c, point - c);

    first >= 0.0 && second >= 0.0 && third >= 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::cube;

    /// A 10 mm cube with its top face removed.
    fn open_cube() -> Mesh {
        without_top(&cube(DVec3::splat(10.0)))
    }

    fn without_top(mesh: &Mesh) -> Mesh {
        let triangles: Vec<[u32; 3]> = mesh
            .triangles()
            .iter()
            .copied()
            .filter(|triangle| {
                let centroid = triangle
                    .iter()
                    .map(|&vertex| mesh.positions()[vertex as usize])
                    .sum::<DVec3>()
                    / 3.0;
                centroid.z < 4.9
            })
            .collect();

        Mesh::new(mesh.positions().to_vec(), triangles).expect("the filtered mesh is valid")
    }

    #[test]
    fn a_closed_solid_has_no_boundary_loops() {
        let solid = cube(DVec3::splat(10.0));
        assert!(boundary_loops(&solid).is_empty());
        assert_eq!(fill_holes(&solid).unwrap(), solid);
    }

    #[test]
    fn a_missing_face_shows_up_as_one_loop_of_four_vertices() {
        let loops = boundary_loops(&open_cube());

        assert_eq!(loops.len(), 1);
        assert_eq!(loops[0].len(), 4);
    }

    #[test]
    fn filling_the_hole_restores_the_volume() {
        let repaired = fill_holes(&open_cube()).expect("the open cube is manifold");

        assert!(repaired.is_watertight());
        assert!((repaired.signed_volume() - 1000.0).abs() < 1e-9);
        // Two triangles were missing on the 10 mm cube.
        assert_eq!(repaired.triangle_count(), 12);
    }

    #[test]
    fn the_patch_is_wound_outwards() {
        // A wrongly wound patch would still be watertight but negative in
        // volume, which is exactly the silent failure this test exists for.
        let repaired = fill_holes(&open_cube()).expect("repairable");

        assert!(repaired.signed_volume() > 0.0);
    }

    #[test]
    fn two_holes_are_both_filled() {
        let mut mesh = without_top(&cube(DVec3::splat(10.0)));
        // Remove the bottom face as well.
        let triangles: Vec<[u32; 3]> = mesh
            .triangles()
            .iter()
            .copied()
            .filter(|triangle| {
                let centroid = triangle
                    .iter()
                    .map(|&vertex| mesh.positions()[vertex as usize])
                    .sum::<DVec3>()
                    / 3.0;
                centroid.z > -4.9
            })
            .collect();
        mesh = Mesh::new(mesh.positions().to_vec(), triangles).expect("valid");

        assert_eq!(boundary_loops(&mesh).len(), 2);

        let repaired = fill_holes(&mesh).expect("repairable");
        assert!(repaired.is_watertight());
        assert!((repaired.signed_volume() - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn a_non_manifold_surface_is_refused_instead_of_guessed_at() {
        // Three triangles sharing one edge: no unambiguous hole to fill.
        let positions = vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(10.0, 0.0, 0.0),
            DVec3::new(0.0, 10.0, 0.0),
            DVec3::new(0.0, 0.0, 10.0),
            DVec3::new(0.0, -10.0, 0.0),
        ];
        let triangles = vec![[0, 1, 2], [0, 1, 3], [0, 1, 4]];
        let mesh = Mesh::new(positions, triangles).expect("valid");

        assert!(fill_holes(&mesh).is_err());
    }

    #[test]
    fn a_single_triangle_loop_is_filled() {
        // Three boundary edges, one loop, one new triangle.
        let positions = vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(10.0, 0.0, 0.0),
            DVec3::new(0.0, 10.0, 0.0),
        ];
        let mesh = Mesh::new(positions, vec![[0, 1, 2]]).expect("valid");

        let repaired = fill_holes(&mesh).expect("repairable");

        assert_eq!(repaired.triangle_count(), 2);
        // Two coincident triangles enclose nothing.
        assert!(repaired.signed_volume().abs() < 1e-9);
    }

    /// The same cube with the listed triangles reversed.
    fn with_flipped(mesh: &Mesh, indices: &[usize]) -> Mesh {
        let mut triangles = mesh.triangles().to_vec();
        for &index in indices {
            triangles[index].swap(1, 2);
        }
        Mesh::new(mesh.positions().to_vec(), triangles).expect("valid")
    }

    /// Two meshes in one, offset so they stay disjoint shells.
    fn merge(first: &Mesh, first_offset: DVec3, second: &Mesh, second_offset: DVec3) -> Mesh {
        let mut positions = Vec::new();
        let mut triangles = Vec::new();

        for (mesh, offset) in [(first, first_offset), (second, second_offset)] {
            let base = positions.len() as u32;
            positions.extend(mesh.positions().iter().map(|point| *point + offset));
            triangles.extend(
                mesh.triangles()
                    .iter()
                    .map(|triangle| [triangle[0] + base, triangle[1] + base, triangle[2] + base]),
            );
        }

        Mesh::new(positions, triangles).expect("valid")
    }

    #[test]
    fn a_consistent_solid_is_left_alone() {
        let solid = cube(DVec3::splat(10.0));

        assert_eq!(unify_normals(&solid).unwrap(), solid);
    }

    #[test]
    fn two_opposing_triangles_are_turned_around() {
        let broken = with_flipped(&cube(DVec3::splat(10.0)), &[0, 3]);
        assert!(broken.topology_report().inconsistently_oriented_edges > 0);

        let fixed = unify_normals(&broken).expect("a manifold surface is fixable");

        assert_eq!(fixed.topology_report().inconsistently_oriented_edges, 0);
        assert!(fixed.is_watertight());
        assert!((fixed.signed_volume() - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn an_inside_out_solid_is_turned_outwards() {
        let outward = cube(DVec3::splat(10.0));
        let all: Vec<usize> = (0..outward.triangle_count()).collect();
        let inverted = with_flipped(&outward, &all);
        assert!((inverted.signed_volume() + 1000.0).abs() < 1e-9);

        let fixed = unify_normals(&inverted).expect("fixable");

        // The volume, not the winding of some arbitrary triangle, decides which
        // side is outside.
        assert!((fixed.signed_volume() - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn disjoint_shells_are_oriented_independently() {
        let outward = cube(DVec3::splat(10.0));
        let all: Vec<usize> = (0..outward.triangle_count()).collect();
        let inverted = with_flipped(&outward, &all);
        let combined = merge(&outward, DVec3::ZERO, &inverted, DVec3::new(50.0, 0.0, 0.0));

        let fixed = unify_normals(&combined).expect("fixable");

        // Both cubes contribute positively, so the inverted shell was corrected
        // on its own instead of dragging the whole mesh with it.
        assert!((fixed.signed_volume() - 2000.0).abs() < 1e-9);
    }

    #[test]
    fn alignment_refuses_a_non_manifold_surface() {
        let positions = vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(10.0, 0.0, 0.0),
            DVec3::new(0.0, 10.0, 0.0),
            DVec3::new(0.0, 0.0, 10.0),
            DVec3::new(0.0, -10.0, 0.0),
        ];
        let triangles = vec![[0, 1, 2], [0, 1, 3], [0, 1, 4]];
        let mesh = Mesh::new(positions, triangles).expect("valid");

        assert!(unify_normals(&mesh).is_err());
    }
}
