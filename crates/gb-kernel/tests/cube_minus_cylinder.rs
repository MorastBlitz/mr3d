//! End-to-end check of the whole geometry pipeline:
//! build a solid, write it as a real STL file, read it back, cut a bore,
//! write that, read it again.
//!
//! This is the test that says the pieces compose. Unit tests prove each stage in
//! isolation; this one proves the frames line up — units, welding, winding and
//! the float round trip through STL's `f32` coordinates.

use std::f64::consts::TAU;

use gb_core::{DVec3, Mesh, Progress};
use gb_io::{read_stl, write_stl_binary};
use gb_kernel::{cube, cylinder, difference};

/// Volume of a regular `segments`-gon prism of the given radius and height,
/// which is what a tessellated cylinder actually is.
fn tessellated_prism_volume(radius: f64, height: f64, segments: u32) -> f64 {
    let n = segments as f64;
    0.5 * n * radius * radius * (TAU / n).sin() * height
}

fn assert_solid(mesh: &Mesh, expected_volume: f64, tolerance: f64, what: &str) {
    assert!(mesh.is_watertight(), "{what}: surface is not closed");
    let volume = mesh.signed_volume();
    assert!(
        (volume - expected_volume).abs() <= tolerance,
        "{what}: volume {volume} vs expected {expected_volume} (tolerance {tolerance})"
    );
}

#[test]
fn stl_round_trip_then_boolean_then_stl_round_trip() {
    let segments = 96;
    let block_size = 10.0;
    let bore_radius = 3.0;

    // 1. A fresh cube, through the file format and back.
    let block = cube(DVec3::splat(block_size));
    let block_bytes = write_stl_binary(&block);
    let imported = read_stl(&block_bytes).expect("exported cube must re-import");

    assert_eq!(imported.triangle_count(), 12);
    assert_eq!(
        imported.vertex_count(),
        8,
        "STL has no shared vertices, so importing must weld them"
    );
    // STL stores f32 coordinates, so the volume is only accurate to ~1e-4 here.
    assert_solid(&imported, block_size.powi(3), 1e-3, "imported cube");

    // 2. Bore a through hole.
    let bore = cylinder(bore_radius, 2.0 * block_size, segments);
    let result =
        difference(&imported, &bore, &Progress::silent()).expect("difference must succeed");

    let expected = block_size.powi(3) - tessellated_prism_volume(bore_radius, block_size, segments);
    assert_solid(&result, expected, 1e-3, "bored block");

    // 3. The cut result must survive its own file round trip, which is where a
    //    subtly non-manifold boolean result would finally show up.
    let result_bytes = write_stl_binary(&result);
    let reread = read_stl(&result_bytes).expect("drilled block must re-import");

    assert_solid(&reread, expected, 1e-3, "re-imported bored block");
    assert!(
        reread.triangle_count() > 12,
        "the bore must have added geometry, got {} triangles",
        reread.triangle_count()
    );
}
