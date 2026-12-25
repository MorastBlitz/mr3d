//! The repair story a user actually has: a downloaded STL is open, every
//! boolean refuses it, and filling the hole makes it usable.
//!
//! This goes through the file format on purpose. A repair that only works on a
//! mesh built in memory would prove nothing about imported geometry, and welding
//! during import is exactly where an open surface can appear or disappear.

use gb_core::{DVec3, Mesh, Progress};
use gb_io::{read_stl, write_stl_binary};
use gb_kernel::{Operation, cylinder, fill_holes, unify_normals};

/// A 20 mm cube with two faces reversed, i.e. an inconsistently wound surface.
fn flipped_cube() -> Mesh {
    let solid = gb_kernel::cube(DVec3::splat(20.0));
    let mut triangles = solid.triangles().to_vec();
    triangles[0].swap(1, 2);
    triangles[5].swap(1, 2);

    Mesh::new(solid.positions().to_vec(), triangles).expect("valid")
}

/// A 20 mm cube with its top face removed, i.e. an open surface.
fn open_cube() -> Mesh {
    let solid = gb_kernel::cube(DVec3::splat(20.0));
    let triangles: Vec<[u32; 3]> = solid
        .triangles()
        .iter()
        .copied()
        .filter(|triangle| {
            let centroid = triangle
                .iter()
                .map(|&vertex| solid.positions()[vertex as usize])
                .sum::<DVec3>()
                / 3.0;
            centroid.z < 9.9
        })
        .collect();

    Mesh::new(solid.positions().to_vec(), triangles).expect("the filtered mesh is valid")
}

#[test]
fn a_broken_stl_becomes_a_usable_solid_after_repair() {
    let broken = open_cube();
    assert!(!broken.is_watertight(), "the fixture must be open");

    // Through the file format, exactly like a download.
    let bytes = write_stl_binary(&broken);
    let imported = read_stl(&bytes).expect("binary STL parses after welding");
    assert!(
        !imported.is_watertight(),
        "welding must not silently close the hole"
    );

    let drill = cylinder(3.0, 40.0, 48);

    // An open operand is refused, which is the reason repair exists.
    let refused = gb_kernel::apply(
        Operation::Difference,
        &imported,
        &drill,
        &Progress::silent(),
    );
    assert!(refused.is_err(), "an open mesh must not reach the kernel");

    // After repair the same boolean works and stays watertight.
    let repaired = fill_holes(&imported).expect("the open cube is repairable");
    assert!(repaired.is_watertight());
    assert!((repaired.signed_volume() - 8000.0).abs() < 1e-6);

    let result = gb_kernel::apply(
        Operation::Difference,
        &repaired,
        &drill,
        &Progress::silent(),
    )
    .expect("a closed solid is a valid operand");

    assert!(result.is_watertight());
    // The bore removes less than the drill's own volume, so the result must be
    // smaller than the block but still substantial.
    assert!(result.signed_volume() < 8000.0);
    assert!(result.signed_volume() > 7000.0);
}

#[test]
fn a_stl_with_flipped_faces_is_repaired_as_well() {
    let broken = flipped_cube();
    assert!(
        broken.topology_report().inconsistently_oriented_edges > 0,
        "the fixture must be inconsistent"
    );

    let imported = read_stl(&write_stl_binary(&broken)).expect("binary STL parses");
    let drill = cylinder(3.0, 40.0, 48);
    assert!(
        gb_kernel::apply(
            Operation::Difference,
            &imported,
            &drill,
            &Progress::silent()
        )
        .is_err(),
        "an inconsistently wound mesh must not reach the kernel"
    );

    let repaired = unify_normals(&imported).expect("a manifold surface is fixable");

    assert!(repaired.is_watertight());
    assert!((repaired.signed_volume() - 8000.0).abs() < 1e-6);
}
