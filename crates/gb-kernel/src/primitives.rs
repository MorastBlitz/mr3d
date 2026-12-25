//! Parametric primitives.
//!
//! Each primitive is generated directly as a closed triangle mesh: seams are
//! welded by construction (no duplicated vertices along a UV seam, a single
//! vertex at each pole) because a duplicated seam leaves every seam edge with
//! one use, which is exactly what "not watertight" means.

use std::f64::consts::{PI, TAU};

use gb_core::{DVec3, Mesh};

/// Below this radius an end of a cone counts as an apex.
const APEX_EPSILON: f64 = 1e-9;

/// Wraps generated geometry, which is valid by construction.
///
/// A panic here can only mean a generator bug, and the tests below cover every
/// generator with both a volume and a topology assertion.
fn build(positions: Vec<DVec3>, indices: Vec<[u32; 3]>) -> Mesh {
    Mesh::new(positions, indices).expect("generated primitive must be valid by construction")
}

/// Axis-aligned box of the given edge lengths, centred on the origin.
pub fn cube(size: DVec3) -> Mesh {
    let half = size * 0.5;
    let corner = |x: f64, y: f64, z: f64| DVec3::new(x * half.x, y * half.y, z * half.z);

    let positions = vec![
        corner(-1.0, -1.0, -1.0),
        corner(1.0, -1.0, -1.0),
        corner(1.0, 1.0, -1.0),
        corner(-1.0, 1.0, -1.0),
        corner(-1.0, -1.0, 1.0),
        corner(1.0, -1.0, 1.0),
        corner(1.0, 1.0, 1.0),
        corner(-1.0, 1.0, 1.0),
    ];
    let indices = vec![
        // -Z, +Z, -Y, +Y, -X, +X
        [0, 3, 2],
        [0, 2, 1],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [3, 7, 6],
        [3, 6, 2],
        [0, 4, 7],
        [0, 7, 3],
        [1, 2, 6],
        [1, 6, 5],
    ];
    build(positions, indices)
}

/// Right circular cylinder along `+Z`, centred on the origin.
pub fn cylinder(radius: f64, height: f64, segments: u32) -> Mesh {
    cone(radius, radius, height, segments)
}

/// Cone or cone frustum along `+Z`, centred on the origin.
///
/// A radius of zero at either end produces a true apex, so this covers the
/// cylinder (`r0 == r1`), the cone (`r1 == 0`) and the truncated cone.
pub fn cone(radius_bottom: f64, radius_top: f64, height: f64, segments: u32) -> Mesh {
    let count = segments.max(3) as usize;
    let half_height = height * 0.5;
    let has_bottom = radius_bottom > APEX_EPSILON;
    let has_top = radius_top > APEX_EPSILON;

    if !has_bottom && !has_top {
        return Mesh::empty();
    }

    let mut positions: Vec<DVec3> = Vec::with_capacity(count * 2 + 2);
    let mut indices: Vec<[u32; 3]> = Vec::with_capacity(count * 6);

    /// Appends one ring of `count` vertices and returns its first index.
    fn push_ring(positions: &mut Vec<DVec3>, count: usize, radius: f64, z: f64) -> u32 {
        let start = positions.len() as u32;
        for index in 0..count {
            let angle = TAU * index as f64 / count as f64;
            positions.push(DVec3::new(radius * angle.cos(), radius * angle.sin(), z));
        }
        start
    }

    let bottom_ring =
        has_bottom.then(|| push_ring(&mut positions, count, radius_bottom, -half_height));
    let top_ring = has_top.then(|| push_ring(&mut positions, count, radius_top, half_height));

    let bottom_apex = (!has_bottom).then(|| {
        positions.push(DVec3::new(0.0, 0.0, -half_height));
        (positions.len() - 1) as u32
    });
    let top_apex = (!has_top).then(|| {
        positions.push(DVec3::new(0.0, 0.0, half_height));
        (positions.len() - 1) as u32
    });

    // One centre vertex per cap, outside the loop: a per-triangle centre would
    // leave every radial cap edge used only once, i.e. an open surface.
    let bottom_centre = bottom_ring.map(|_| {
        positions.push(DVec3::new(0.0, 0.0, -half_height));
        (positions.len() - 1) as u32
    });
    let top_centre = top_ring.map(|_| {
        positions.push(DVec3::new(0.0, 0.0, half_height));
        (positions.len() - 1) as u32
    });

    for index in 0..count {
        let next = (index + 1) % count;
        let at = |start: u32, offset: usize| start + (offset % count) as u32;

        // Side: always wound so the normal points away from the axis.
        match (bottom_ring, top_ring) {
            (Some(bottom), Some(top)) => {
                indices.push([at(bottom, index), at(bottom, next), at(top, next)]);
                indices.push([at(bottom, index), at(top, next), at(top, index)]);
            }
            (Some(bottom), None) => {
                let apex = top_apex.expect("absent top ring means an apex exists");
                indices.push([at(bottom, index), at(bottom, next), apex]);
            }
            (None, Some(top)) => {
                let apex = bottom_apex.expect("absent bottom ring means an apex exists");
                indices.push([apex, at(top, next), at(top, index)]);
            }
            (None, None) => unreachable!("both radii zero was handled above"),
        }

        if let (Some(bottom), Some(centre)) = (bottom_ring, bottom_centre) {
            indices.push([centre, at(bottom, next), at(bottom, index)]);
        }
        if let (Some(top), Some(centre)) = (top_ring, top_centre) {
            indices.push([centre, at(top, index), at(top, next)]);
        }
    }

    build(positions, indices)
}

/// UV sphere.
///
/// `segments` runs around the `+Z` axis, `rings` from pole to pole. Each pole is
/// a single vertex, so no degenerate or open seam edges are produced.
pub fn sphere(radius: f64, segments: u32, rings: u32) -> Mesh {
    let count = segments.max(3) as usize;
    let rings = rings.max(2) as usize;

    let mut positions = vec![DVec3::new(0.0, 0.0, radius)];
    let north = 0u32;

    // Interior latitude rings, `rings - 1` of them.
    let mut ring_starts = Vec::with_capacity(rings - 1);
    for ring in 1..rings {
        let phi = PI * ring as f64 / rings as f64;
        let (sin_phi, cos_phi) = phi.sin_cos();
        ring_starts.push(positions.len() as u32);
        for index in 0..count {
            let theta = TAU * index as f64 / count as f64;
            positions.push(DVec3::new(
                radius * sin_phi * theta.cos(),
                radius * sin_phi * theta.sin(),
                radius * cos_phi,
            ));
        }
    }

    positions.push(DVec3::new(0.0, 0.0, -radius));
    let south = (positions.len() - 1) as u32;

    let mut indices = Vec::with_capacity(count * rings * 2);
    let vertex_at = |ring: usize, index: usize| ring_starts[ring] + index as u32;

    // North cap.
    for index in 0..count {
        let next = (index + 1) % count;
        indices.push([north, vertex_at(0, index), vertex_at(0, next)]);
    }

    // Bands between interior rings.
    for ring in 0..ring_starts.len() - 1 {
        for index in 0..count {
            let next = (index + 1) % count;
            let upper_left = vertex_at(ring, index);
            let upper_right = vertex_at(ring, next);
            let lower_left = vertex_at(ring + 1, index);
            let lower_right = vertex_at(ring + 1, next);
            indices.push([lower_left, lower_right, upper_right]);
            indices.push([lower_left, upper_right, upper_left]);
        }
    }

    // South cap.
    let last = ring_starts.len() - 1;
    for index in 0..count {
        let next = (index + 1) % count;
        indices.push([south, vertex_at(last, next), vertex_at(last, index)]);
    }

    build(positions, indices)
}

/// Torus with its hole along `+Z`, centred on the origin.
pub fn torus(
    major_radius: f64,
    minor_radius: f64,
    major_segments: u32,
    minor_segments: u32,
) -> Mesh {
    let major_count = major_segments.max(3) as usize;
    let minor_count = minor_segments.max(3) as usize;

    let mut positions = Vec::with_capacity(major_count * minor_count);
    for major in 0..major_count {
        let theta = TAU * major as f64 / major_count as f64;
        let (sin_theta, cos_theta) = theta.sin_cos();
        for minor in 0..minor_count {
            let phi = TAU * minor as f64 / minor_count as f64;
            let (sin_phi, cos_phi) = phi.sin_cos();
            let distance = major_radius + minor_radius * cos_phi;
            positions.push(DVec3::new(
                distance * cos_theta,
                distance * sin_theta,
                minor_radius * sin_phi,
            ));
        }
    }

    let vertex_at = |major: usize, minor: usize| {
        ((major % major_count) * minor_count + (minor % minor_count)) as u32
    };

    let mut indices = Vec::with_capacity(major_count * minor_count * 2);
    for major in 0..major_count {
        for minor in 0..minor_count {
            let a = vertex_at(major, minor);
            let b = vertex_at(major + 1, minor);
            let c = vertex_at(major + 1, minor + 1);
            let d = vertex_at(major, minor + 1);
            indices.push([a, b, c]);
            indices.push([a, c, d]);
        }
    }

    build(positions, indices)
}

/// Square pyramid: base at the bottom, apex on `+Z`, centred on the origin.
pub fn pyramid(base: f64, height: f64) -> Mesh {
    let half = base * 0.5;
    let half_height = height * 0.5;

    let positions = vec![
        DVec3::new(-half, -half, -half_height),
        DVec3::new(half, -half, -half_height),
        DVec3::new(half, half, -half_height),
        DVec3::new(-half, half, -half_height),
        DVec3::new(0.0, 0.0, -half_height),
        DVec3::new(0.0, 0.0, half_height),
    ];

    let base_centre = 4;
    let apex = 5;
    let indices = vec![
        // Base, facing -Z.
        [base_centre, 1, 0],
        [base_centre, 2, 1],
        [base_centre, 3, 2],
        [base_centre, 0, 3],
        // Sides.
        [0, 1, apex],
        [1, 2, apex],
        [2, 3, apex],
        [3, 0, apex],
    ];

    build(positions, indices)
}

/// Wedge: a box whose top face is replaced by a slope rising towards `-X`.
///
/// This is the shape 3D Builder offers as "wedge" and the one useful for
/// printable overhangs, so it is defined by its bounding box size.
pub fn wedge(size: DVec3) -> Mesh {
    let half = size * 0.5;
    let corner = |x: f64, y: f64, z: f64| DVec3::new(x * half.x, y * half.y, z * half.z);

    let positions = vec![
        corner(-1.0, -1.0, -1.0),
        corner(1.0, -1.0, -1.0),
        corner(1.0, 1.0, -1.0),
        corner(-1.0, 1.0, -1.0),
        corner(-1.0, -1.0, 1.0),
        corner(-1.0, 1.0, 1.0),
    ];

    let indices = vec![
        // Bottom.
        [0, 3, 2],
        [0, 2, 1],
        // Slanted top.
        [1, 2, 5],
        [1, 5, 4],
        // Vertical back at -X.
        [0, 5, 3],
        [0, 4, 5],
        // Triangular ends.
        [0, 1, 4],
        [3, 5, 2],
    ];

    build(positions, indices)
}

/// A prism with a regular hexagon as its base, centred on the origin.
/// `radius` reaches the corners.
pub fn hexagon(radius: f64, height: f64) -> Mesh {
    cylinder(radius, height, 6)
}

/// A regular tetrahedron standing on one face, half its height above and half
/// below the origin.
pub fn tetrahedron(edge: f64) -> Mesh {
    let radius = edge / 3.0_f64.sqrt();
    let half = edge * (2.0_f64 / 3.0).sqrt() * 0.5;
    let mut positions: Vec<DVec3> = (0..3)
        .map(|corner| {
            let angle = f64::from(corner) * std::f64::consts::TAU / 3.0;
            DVec3::new(radius * angle.cos(), radius * angle.sin(), -half)
        })
        .collect();
    positions.push(DVec3::new(0.0, 0.0, half));

    build(positions, vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use gb_core::TopologyReport;

    /// Both halves of a primitive's contract: closed surface and correct volume.
    fn assert_solid(mesh: &Mesh, expected_volume: f64, tolerance: f64, what: &str) {
        let report: TopologyReport = mesh.topology_report();
        assert!(report.is_watertight(), "{what}: not watertight: {report:?}");
        let volume = mesh.signed_volume();
        assert!(
            (volume - expected_volume).abs() <= tolerance,
            "{what}: volume {volume} vs expected {expected_volume}"
        );
    }

    #[test]
    fn cube_is_a_solid_of_the_requested_size() {
        let mesh = cube(DVec3::new(10.0, 20.0, 30.0));
        assert_solid(&mesh, 6000.0, 1e-9, "cube");
        assert_eq!(mesh.vertex_count(), 8);
        assert_eq!(mesh.triangle_count(), 12);
    }

    #[test]
    fn cylinder_volume_matches_the_tessellated_cylinder() {
        let (radius, height, segments) = (5.0, 20.0, 128);
        let mesh = cylinder(radius, height, segments);
        // A tessellated cylinder is a regular n-gon prism, slightly smaller than
        // the analytic volume; that is the number a correct tessellation yields.
        let n = segments as f64;
        let area = 0.5 * n * radius * radius * (TAU / n).sin();
        assert_solid(&mesh, area * height, 1e-6, "cylinder");
    }

    #[test]
    fn cone_has_one_third_of_the_equivalent_cylinder_volume() {
        let (radius, height) = (6.0, 15.0);
        let mesh = cone(radius, 0.0, height, 256);
        let analytic = PI * radius * radius * height / 3.0;
        // 256 segments: the tessellation error is well under 1 mm³ here.
        assert_solid(&mesh, analytic, 1.0, "cone");
    }

    #[test]
    fn frustum_volume_matches_the_analytic_formula() {
        let (r0, r1, height) = (8.0, 3.0, 12.0);
        let mesh = cone(r0, r1, height, 256);
        let analytic = PI * height / 3.0 * (r0 * r0 + r0 * r1 + r1 * r1);
        assert_solid(&mesh, analytic, 1.5, "frustum");
    }

    #[test]
    fn sphere_volume_approaches_four_thirds_pi_r_cubed() {
        let radius = 10.0;
        let mesh = sphere(radius, 256, 128);
        let analytic = 4.0 / 3.0 * PI * radius.powi(3);
        assert_solid(&mesh, analytic, 5.0, "sphere");
        // Two pole vertices plus (rings - 1) interior latitude rings.
        assert_eq!(mesh.vertex_count(), 2 + (128 - 1) * 256);
    }

    #[test]
    fn torus_volume_matches_two_pi_squared_r_r_squared() {
        let (major, minor) = (10.0, 3.0);
        let mesh = torus(major, minor, 192, 96);
        let analytic = 2.0 * PI * PI * major * minor * minor;
        assert_solid(&mesh, analytic, 5.0, "torus");
    }

    #[test]
    fn pyramid_volume_is_one_third_base_times_height() {
        let (base, height) = (10.0, 12.0);
        let mesh = pyramid(base, height);
        assert_solid(&mesh, base * base * height / 3.0, 1e-9, "pyramid");
    }

    #[test]
    fn wedge_has_half_the_volume_of_its_bounding_box() {
        let size = DVec3::new(8.0, 6.0, 4.0);
        let mesh = wedge(size);
        assert_solid(&mesh, 0.5 * size.x * size.y * size.z, 1e-9, "wedge");
    }

    #[test]
    fn degenerate_segment_counts_are_clamped_not_panicking() {
        for mesh in [cylinder(1.0, 1.0, 0), sphere(1.0, 1, 1)] {
            assert!(mesh.is_watertight());
        }
    }

    #[test]
    fn collapsing_both_cone_radii_yields_an_empty_mesh() {
        assert!(cone(0.0, 0.0, 5.0, 32).is_empty());
    }

    #[test]
    fn primitives_are_centred_on_the_origin() {
        let mesh = cube(DVec3::splat(10.0));
        let centre = mesh.bounds().center();
        assert!(centre.length() < 1e-12, "cube centre drifted to {centre:?}");
    }

    #[test]
    fn hexagon_prism_is_solid_with_the_analytic_volume() {
        let area = 1.5 * 3.0_f64.sqrt() * 100.0;
        assert_solid(&hexagon(10.0, 5.0), area * 5.0, 1e-6, "hexagon");
    }

    #[test]
    fn tetrahedron_is_solid_with_the_analytic_volume() {
        let volume = 1000.0 / (6.0 * 2.0_f64.sqrt());
        assert_solid(&tetrahedron(10.0), volume, 1e-6, "tetrahedron");
    }
}
