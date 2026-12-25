//! Safe wrapper around the [manifold3d] CSG kernel.
//!
//! This is the only crate in the workspace allowed to contain `unsafe`. It
//! exposes exactly what the geometry kernel needs — build a solid from a
//! [`Mesh`], run a boolean, read the result back — and nothing else. Everything
//! above it works on plain Rust types.
//!
//! # Ownership model
//!
//! The C API has two allocation styles: `manifold_alloc_*` returns memory that
//! must be released with `manifold_delete_*`, while `manifold_destruct_*` only
//! runs the destructor and does not free. Every handle here is owned by a
//! guard whose `Drop` calls the matching `delete`, so an early `return Err`
//! cannot leak a kernel object.
//!
//! # Build requirement
//!
//! `manifold-csg-sys` clones the pinned upstream C++ sources at build time and
//! compiles them with CMake, so a build needs `git`, `cmake` and a C++
//! compiler, plus network access on a cold cache.
//!
//! [manifold3d]: https://github.com/elalish/manifold

use std::ffi::c_void;
use std::fmt;
use std::ptr::NonNull;

use gb_core::{DVec2, DVec3, GbError, Mesh, Result};
use manifold_csg_sys as sys;

/// A Boolean set operation between two solids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BooleanOp {
    Union,
    Difference,
    Intersection,
}

impl BooleanOp {
    fn to_sys(self) -> sys::ManifoldOpType {
        match self {
            Self::Union => sys::ManifoldOpType::Add,
            Self::Difference => sys::ManifoldOpType::Subtract,
            Self::Intersection => sys::ManifoldOpType::Intersect,
        }
    }
}

/// A kernel-owned solid.
///
/// Immutable from the caller's side: booleans consume references and produce a
/// new solid, so a `Solid` can be shared read-only between jobs.
pub struct Solid {
    handle: RawManifold,
}

// SAFETY: the handle refers to kernel-owned memory with no thread affinity, and
// every operation reachable through `&Solid` either only reads it or allocates a
// new solid. Sending a solid to a worker thread therefore moves exclusive
// ownership of that memory and is sound.
unsafe impl Send for Solid {}

impl Solid {
    /// Imports a mesh into the kernel.
    ///
    /// Fails with [`GbError::OperationFailed`] if the kernel rejects the mesh,
    /// which happens for non-manifold or inconsistently oriented input.
    pub fn from_mesh(mesh: &Mesh) -> Result<Self> {
        if mesh.is_empty() {
            return Err(GbError::InvalidMesh(
                "cannot build a solid from a mesh without triangles".to_owned(),
            ));
        }

        let mut vert_props = Vec::with_capacity(mesh.vertex_count() * VERTEX_PROPS);
        for position in mesh.positions() {
            vert_props.push(position.x);
            vert_props.push(position.y);
            vert_props.push(position.z);
        }
        let tri_verts: Vec<u64> = mesh
            .triangles()
            .iter()
            .flat_map(|tri| tri.iter().map(|&index| u64::from(index)))
            .collect();

        let mesh_gl = MeshGl64::alloc()?;
        // SAFETY: `vert_props` holds `vertex_count * 3` f64 values and
        // `tri_verts` holds `triangle_count * 3` indices, both matching the
        // lengths passed. The buffers outlive the call.
        unsafe {
            sys::manifold_meshgl64(
                mesh_gl.ptr(),
                vert_props.as_ptr(),
                mesh.vertex_count(),
                VERTEX_PROPS,
                tri_verts.as_ptr(),
                mesh.triangle_count(),
            );
        }

        let handle = RawManifold::alloc()?;
        // SAFETY: both handles are live and owned by local guards.
        unsafe {
            sys::manifold_of_meshgl64(handle.ptr(), mesh_gl.ptr());
        }
        handle.check_status()?;
        Ok(Self { handle })
    }

    /// Applies a Boolean operation, returning a new solid.
    pub fn boolean(a: &Solid, b: &Solid, op: BooleanOp) -> Result<Self> {
        let handle = RawManifold::alloc()?;
        // SAFETY: all three handles are live; the result goes into `handle` and
        // the operands are only read.
        unsafe {
            sys::manifold_boolean(handle.ptr(), a.handle.ptr(), b.handle.ptr(), op.to_sys());
        }
        handle.check_status()?;
        Ok(Self { handle })
    }

    /// `a ∪ b`.
    pub fn union(a: &Solid, b: &Solid) -> Result<Self> {
        Self::boolean(a, b, BooleanOp::Union)
    }

    /// `a \ b`.
    pub fn difference(a: &Solid, b: &Solid) -> Result<Self> {
        Self::boolean(a, b, BooleanOp::Difference)
    }

    /// `a ∩ b`.
    pub fn intersection(a: &Solid, b: &Solid) -> Result<Self> {
        Self::boolean(a, b, BooleanOp::Intersection)
    }

    /// A prism over flat outlines, from `z = 0` to `height`.
    ///
    /// Outlines that run the other way round are holes. `inset` shrinks the
    /// area by that many millimetres; if nothing is left the solid is empty.
    pub fn extrude(contours: &[Vec<DVec2>], inset: f64, height: f64) -> Result<Self> {
        let outlines: Vec<Polygon> = contours
            .iter()
            .filter(|points| points.len() >= 3)
            .map(|points| Polygon::new(points))
            .collect::<Result<_>>()?;
        if outlines.is_empty() {
            return Err(GbError::InvalidMesh("nothing to extrude".to_owned()));
        }
        let pointers: Vec<*mut sys::ManifoldSimplePolygon> =
            outlines.iter().map(|outline| outline.0.as_ptr()).collect();
        let raw = owned(unsafe { sys::manifold_alloc_polygons() }, "polygons")?;
        let section = owned(unsafe { sys::manifold_alloc_cross_section() }, "section")?;
        let shrunk = owned(unsafe { sys::manifold_alloc_cross_section() }, "section")?;
        let flat = owned(unsafe { sys::manifold_alloc_polygons() }, "polygons")?;
        let handle = RawManifold::alloc()?;
        // SAFETY: every handle was just allocated or is owned by `outlines`,
        // and each allocation is deleted exactly once below.
        unsafe {
            sys::manifold_polygons(raw.as_ptr(), pointers.as_ptr(), pointers.len());
            sys::manifold_cross_section_of_polygons(
                section.as_ptr(),
                raw.as_ptr(),
                sys::ManifoldFillRule::NonZero,
            );
            sys::manifold_cross_section_offset(
                shrunk.as_ptr(),
                section.as_ptr(),
                -inset,
                sys::ManifoldJoinType::Miter,
                2.0,
                0,
            );
            sys::manifold_cross_section_to_polygons(flat.as_ptr(), shrunk.as_ptr());
            sys::manifold_extrude(handle.ptr(), flat.as_ptr(), height, 0, 0.0, 1.0, 1.0);
            sys::manifold_delete_polygons(raw.as_ptr());
            sys::manifold_delete_cross_section(section.as_ptr());
            sys::manifold_delete_cross_section(shrunk.as_ptr());
            sys::manifold_delete_polygons(flat.as_ptr());
        }
        // An area shrunk to nothing is reported as an invalid construction.
        if handle.check_status().is_err() && inset > 0.0 {
            return Self::empty();
        }
        handle.check_status()?;
        Ok(Self { handle })
    }

    fn empty() -> Result<Self> {
        let handle = RawManifold::alloc()?;
        // SAFETY: the handle is live.
        unsafe { sys::manifold_empty(handle.ptr()) };
        Ok(Self { handle })
    }

    /// Splits edges until none is longer than `length`; flat faces stay flat.
    pub fn refine_to_length(&self, length: f64) -> Result<Self> {
        let handle = RawManifold::alloc()?;
        // SAFETY: both handles are live; the source is only read.
        unsafe {
            sys::manifold_refine_to_length(handle.ptr(), self.handle.ptr(), length);
        }
        handle.check_status()?;
        Ok(Self { handle })
    }

    /// The part on the side of the plane `normal · p = offset` that the
    /// normal points to.
    pub fn trim_by_plane(&self, normal: DVec3, offset: f64) -> Result<Self> {
        let handle = RawManifold::alloc()?;
        // SAFETY: both handles are live; the source is only read.
        unsafe {
            sys::manifold_trim_by_plane(
                handle.ptr(),
                self.handle.ptr(),
                normal.x,
                normal.y,
                normal.z,
                offset,
            );
        }
        handle.check_status()?;
        Ok(Self { handle })
    }

    /// Removes detail that deviates less than `tolerance` millimetres.
    pub fn simplify(&self, tolerance: f64) -> Result<Self> {
        let handle = RawManifold::alloc()?;
        // SAFETY: as above.
        unsafe {
            sys::manifold_simplify(handle.ptr(), self.handle.ptr(), tolerance);
        }
        handle.check_status()?;
        Ok(Self { handle })
    }

    /// The cross section at height `at`, extruded from `z = 0` up to `height`.
    pub fn section_prism(&self, at: f64, height: f64) -> Result<Self> {
        // SAFETY: returns null or a handle freed by `manifold_delete_polygons`.
        let polygons = NonNull::new(unsafe { sys::manifold_alloc_polygons() })
            .ok_or_else(|| alloc_failure("manifold_alloc_polygons"))?;
        let handle = RawManifold::alloc()?;
        // SAFETY: all handles are live, and the polygons are freed exactly once.
        unsafe {
            sys::manifold_slice(polygons.as_ptr(), self.handle.ptr(), at);
            sys::manifold_extrude(handle.ptr(), polygons.as_ptr(), height, 0, 0.0, 1.0, 1.0);
            sys::manifold_delete_polygons(polygons.as_ptr());
        }
        handle.check_status()?;
        Ok(Self { handle })
    }

    /// The solid where `field` is greater than `level`, sampled on a grid of
    /// `edge` millimetres inside the box from `min` to `max`.
    pub fn level_set(
        field: &dyn Fn(DVec3) -> f64,
        min: DVec3,
        max: DVec3,
        edge: f64,
        level: f64,
    ) -> Result<Self> {
        unsafe extern "C" fn sample(x: f64, y: f64, z: f64, context: *mut c_void) -> f64 {
            // SAFETY: `context` points at the `&dyn Fn` passed below, which
            // outlives the call.
            let field = unsafe { &*context.cast::<&dyn Fn(DVec3) -> f64>() };
            // A panic must not unwind into C++.
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| field(DVec3::new(x, y, z))))
                .unwrap_or(f64::MIN)
        }

        // SAFETY: returns null or a handle freed by `manifold_delete_box`.
        let bounds = NonNull::new(unsafe { sys::manifold_alloc_box() })
            .ok_or_else(|| alloc_failure("manifold_alloc_box"))?;
        let handle = RawManifold::alloc()?;
        let mut field: &dyn Fn(DVec3) -> f64 = field;
        // SAFETY: the sequential variant calls back on this thread only, while
        // `field` is alive. The box is freed exactly once.
        unsafe {
            sys::manifold_box(bounds.as_ptr(), min.x, min.y, min.z, max.x, max.y, max.z);
            sys::manifold_level_set_seq(
                handle.ptr(),
                Some(sample),
                bounds.as_ptr(),
                edge,
                level,
                edge * 0.05,
                std::ptr::from_mut(&mut field).cast(),
            );
            sys::manifold_delete_box(bounds.as_ptr());
        }
        handle.check_status()?;
        Ok(Self { handle })
    }

    /// Exports the solid back into a [`Mesh`].
    ///
    /// Extra per-vertex properties the kernel may carry are discarded; only
    /// position is kept, because the rest of the project has no use for them.
    pub fn to_mesh(&self) -> Result<Mesh> {
        let mesh_gl = MeshGl64::alloc()?;
        // SAFETY: source handle is live, destination is owned by the guard.
        unsafe {
            sys::manifold_get_meshgl64(mesh_gl.ptr(), self.handle.ptr());
        }

        // SAFETY: all remaining calls are read-only queries on a live handle.
        let (vertex_count, prop_count) = unsafe {
            (
                sys::manifold_meshgl64_num_vert(mesh_gl.ptr()),
                sys::manifold_meshgl64_num_prop(mesh_gl.ptr()),
            )
        };
        if vertex_count == 0 || prop_count < VERTEX_PROPS {
            // An empty result is legal: a difference can remove everything.
            return Ok(Mesh::empty());
        }

        let prop_length = unsafe { sys::manifold_meshgl64_vert_properties_length(mesh_gl.ptr()) };
        let tri_length = unsafe { sys::manifold_meshgl64_tri_length(mesh_gl.ptr()) };
        let mut props = vec![0.0_f64; prop_length];
        let mut tris = vec![0_u64; tri_length];

        // SAFETY: the vectors are sized from the lengths the kernel just
        // reported, and the kernel writes into the caller-provided memory.
        unsafe {
            sys::manifold_meshgl64_vert_properties(props.as_mut_ptr(), mesh_gl.ptr());
            sys::manifold_meshgl64_tri_verts(tris.as_mut_ptr(), mesh_gl.ptr());
        }

        let positions = props
            .chunks_exact(prop_count)
            .map(|vertex| DVec3::new(vertex[0], vertex[1], vertex[2]))
            .collect();

        let triangles = tris
            .chunks_exact(3)
            .map(|tri| [tri[0] as u32, tri[1] as u32, tri[2] as u32])
            .collect();

        Mesh::new(positions, triangles)
    }

    /// Enclosed volume in cubic millimetres.
    pub fn volume(&self) -> f64 {
        // SAFETY: read-only query on a live handle.
        unsafe { sys::manifold_volume(self.handle.ptr()) }
    }

    /// Surface area in square millimetres.
    pub fn surface_area(&self) -> f64 {
        // SAFETY: read-only query on a live handle.
        unsafe { sys::manifold_surface_area(self.handle.ptr()) }
    }

    /// Triangle count as tracked by the kernel.
    pub fn triangle_count(&self) -> usize {
        // SAFETY: read-only query on a live handle.
        unsafe { sys::manifold_num_tri(self.handle.ptr()) }
    }

    /// Vertex count as tracked by the kernel.
    pub fn vertex_count(&self) -> usize {
        // SAFETY: read-only query on a live handle.
        unsafe { sys::manifold_num_vert(self.handle.ptr()) }
    }
}

impl fmt::Debug for Solid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Solid")
            .field("vertices", &self.vertex_count())
            .field("triangles", &self.triangle_count())
            .field("volume", &self.volume())
            .finish()
    }
}

/// Component count per vertex handed to and read from the kernel.
const VERTEX_PROPS: usize = 3;

/// Owned `ManifoldManifold` handle, freed with `manifold_delete_manifold`.
struct RawManifold(NonNull<sys::ManifoldManifold>);

impl RawManifold {
    fn alloc() -> Result<Self> {
        // SAFETY: returns either null or a valid heap handle to be freed by
        // `manifold_delete_manifold`, which is exactly what `Drop` does.
        NonNull::new(unsafe { sys::manifold_alloc_manifold() })
            .map(Self)
            .ok_or_else(|| alloc_failure("manifold_alloc_manifold"))
    }

    fn ptr(&self) -> *mut sys::ManifoldManifold {
        self.0.as_ptr()
    }

    /// Turns a kernel status into a Rust error.
    ///
    /// Every boolean in the project is expected to hand the kernel a
    /// pre-validated mesh, so a non-ok status here is a programming error or a
    /// genuinely malformed import, and either way it is reported with the
    /// kernel's own diagnosis rather than a guess.
    fn check_status(&self) -> Result<()> {
        // SAFETY: read-only query on a live handle.
        let status = unsafe { sys::manifold_status(self.0.as_ptr()) };
        if status.is_ok() {
            Ok(())
        } else {
            Err(GbError::OperationFailed(format!(
                "manifold kernel rejected the geometry with {status:?}"
            )))
        }
    }
}

impl Drop for RawManifold {
    fn drop(&mut self) {
        // SAFETY: `self.0` came from `manifold_alloc_manifold` and is freed
        // exactly once here.
        unsafe { sys::manifold_delete_manifold(self.0.as_ptr()) }
    }
}

/// Owned `ManifoldMeshGL64` handle, freed with `manifold_delete_meshgl64`.
struct MeshGl64(NonNull<sys::ManifoldMeshGL64>);

impl MeshGl64 {
    fn alloc() -> Result<Self> {
        // SAFETY: as for `RawManifold::alloc`.
        NonNull::new(unsafe { sys::manifold_alloc_meshgl64() })
            .map(Self)
            .ok_or_else(|| alloc_failure("manifold_alloc_meshgl64"))
    }

    fn ptr(&self) -> *mut sys::ManifoldMeshGL64 {
        self.0.as_ptr()
    }
}

impl Drop for MeshGl64 {
    fn drop(&mut self) {
        // SAFETY: `self.0` came from `manifold_alloc_meshgl64` and is freed
        // exactly once here.
        unsafe { sys::manifold_delete_meshgl64(self.0.as_ptr()) }
    }
}

fn owned<T>(pointer: *mut T, what: &str) -> Result<NonNull<T>> {
    NonNull::new(pointer).ok_or_else(|| alloc_failure(what))
}

/// Owned `ManifoldSimplePolygon` handle.
struct Polygon(NonNull<sys::ManifoldSimplePolygon>);

impl Polygon {
    fn new(points: &[DVec2]) -> Result<Self> {
        let points: Vec<sys::ManifoldVec2> = points
            .iter()
            .map(|point| sys::ManifoldVec2 {
                x: point.x,
                y: point.y,
            })
            .collect();
        // SAFETY: the allocation is freed by `Drop`.
        let handle = owned(
            unsafe { sys::manifold_alloc_simple_polygon() },
            "simple polygon",
        )?;
        // SAFETY: `points` outlives the call, which copies them.
        unsafe {
            sys::manifold_simple_polygon(handle.as_ptr(), points.as_ptr(), points.len());
        }
        Ok(Self(handle))
    }
}

impl Drop for Polygon {
    fn drop(&mut self) {
        // SAFETY: allocated by `manifold_alloc_simple_polygon`, freed once.
        unsafe { sys::manifold_delete_simple_polygon(self.0.as_ptr()) }
    }
}

fn alloc_failure(function: &str) -> GbError {
    GbError::OperationFailed(format!("{function} returned a null handle"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Axis-aligned cube of edge length `size` with its minimum corner at
    /// `origin`, wound counter-clockwise seen from outside.
    ///
    /// Duplicated from the `gb-core` tests on purpose: the parametric
    /// primitives do not exist yet, and this spike must not depend on code
    /// that has not been written.
    fn cube(origin: DVec3, size: f64) -> Mesh {
        let o = origin;
        let s = size;
        let positions = vec![
            o,
            o + DVec3::new(s, 0.0, 0.0),
            o + DVec3::new(s, s, 0.0),
            o + DVec3::new(0.0, s, 0.0),
            o + DVec3::new(0.0, 0.0, s),
            o + DVec3::new(s, 0.0, s),
            o + DVec3::new(s, s, s),
            o + DVec3::new(0.0, s, s),
        ];
        let triangles = vec![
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
        Mesh::new(positions, triangles).expect("test cube must be valid")
    }

    /// Two unit cubes offset by half an edge, i.e. overlapping in a 0.5^3 cube.
    fn overlapping_pair() -> (Solid, Solid) {
        let a = Solid::from_mesh(&cube(DVec3::ZERO, 1.0)).expect("cube A imports");
        let b = Solid::from_mesh(&cube(DVec3::splat(0.5), 1.0)).expect("cube B imports");
        (a, b)
    }

    #[test]
    fn import_and_export_round_trip_preserves_geometry() {
        let solid = Solid::from_mesh(&cube(DVec3::ZERO, 2.0)).expect("cube imports");
        assert_eq!(solid.vertex_count(), 8);
        assert_eq!(solid.triangle_count(), 12);

        let mesh = solid.to_mesh().expect("cube exports");
        assert_eq!(mesh.vertex_count(), 8);
        assert_eq!(mesh.triangle_count(), 12);
        assert!(mesh.is_watertight());
        assert!((mesh.signed_volume() - 8.0).abs() < 1e-9);
    }

    #[test]
    fn union_volume_follows_inclusion_exclusion() {
        let (a, b) = overlapping_pair();
        let union = Solid::union(&a, &b).expect("union succeeds");

        // 1 + 1 - 0.125 overlap.
        assert!((union.volume() - 1.875).abs() < 1e-9, "{}", union.volume());

        let mesh = union.to_mesh().expect("union exports");
        assert!(mesh.is_watertight());
        assert!((mesh.signed_volume() - 1.875).abs() < 1e-9);
    }

    #[test]
    fn difference_volume_removes_the_overlap() {
        let (a, b) = overlapping_pair();
        let difference = Solid::difference(&a, &b).expect("difference succeeds");

        assert!(
            (difference.volume() - 0.875).abs() < 1e-9,
            "{}",
            difference.volume()
        );
        assert!(difference.to_mesh().expect("exports").is_watertight());
    }

    #[test]
    fn intersection_volume_is_the_overlap() {
        let (a, b) = overlapping_pair();
        let intersection = Solid::intersection(&a, &b).expect("intersection succeeds");

        assert!(
            (intersection.volume() - 0.125).abs() < 1e-9,
            "{}",
            intersection.volume()
        );
        assert!(intersection.to_mesh().expect("exports").is_watertight());
    }

    #[test]
    fn boolean_folds_are_order_independent_for_union() {
        let (a, b) = overlapping_pair();
        let ab = Solid::union(&a, &b).expect("ab");
        let ba = Solid::union(&b, &a).expect("ba");
        assert!((ab.volume() - ba.volume()).abs() < 1e-9);
    }

    #[test]
    fn difference_with_a_disjoint_solid_is_a_no_op() {
        let a = Solid::from_mesh(&cube(DVec3::ZERO, 1.0)).expect("cube");
        let far = Solid::from_mesh(&cube(DVec3::splat(10.0), 1.0)).expect("far cube");
        let result = Solid::difference(&a, &far).expect("difference succeeds");
        assert!((result.volume() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn subtracting_a_covering_solid_yields_an_empty_mesh() {
        let a = Solid::from_mesh(&cube(DVec3::ZERO, 1.0)).expect("cube");
        let big = Solid::from_mesh(&cube(DVec3::splat(-1.0), 3.0)).expect("big cube");
        let result = Solid::difference(&a, &big).expect("difference succeeds");

        assert_eq!(result.triangle_count(), 0);
        assert!(result.to_mesh().expect("exports").is_empty());
    }

    #[test]
    fn open_mesh_is_rejected_by_the_kernel() {
        let open = Mesh::new(vec![DVec3::ZERO, DVec3::X, DVec3::Y], vec![[0, 1, 2]])
            .expect("triangle is a valid mesh");
        let error = Solid::from_mesh(&open).expect_err("a lone triangle is not a solid");
        assert!(matches!(error, GbError::OperationFailed(_)));
    }

    #[test]
    fn empty_mesh_is_rejected_before_reaching_the_kernel() {
        let error = Solid::from_mesh(&Mesh::empty()).expect_err("empty is not a solid");
        assert!(matches!(error, GbError::InvalidMesh(_)));
    }
}
