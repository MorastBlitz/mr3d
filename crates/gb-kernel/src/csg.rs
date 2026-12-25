//! Boolean set operations on solids.
//!
//! This module is the only place in the project that decides *when* a boolean is
//! allowed to run. Operands are validated before they reach the kernel and the
//! result is validated again afterwards, because a silent kernel regression
//! would otherwise put corrupt geometry straight into the document.

use gb_core::{GbError, Mesh, Progress, Result};
use gb_manifold::{BooleanOp, Solid};

/// Which set operation to apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Union,
    Difference,
    Intersection,
}

impl Operation {
    fn to_manifold(self) -> BooleanOp {
        match self {
            Self::Union => BooleanOp::Union,
            Self::Difference => BooleanOp::Difference,
            Self::Intersection => BooleanOp::Intersection,
        }
    }

    /// Short name for progress messages and history entries.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Union => "union",
            Self::Difference => "difference",
            Self::Intersection => "intersection",
        }
    }
}

/// Applies `operation` to two watertight solids.
///
/// Returns [`GbError::NotWatertight`] if either operand is open or non-manifold,
/// and [`GbError::Cancelled`] if `progress` was cancelled. On cancellation
/// nothing is returned to the caller, so an aborted boolean cannot leave a
/// half-built document behind.
pub fn apply(operation: Operation, a: &Mesh, b: &Mesh, progress: &Progress) -> Result<Mesh> {
    progress.report(0.0, "checking operands");
    validate_operand(a, "first")?;
    validate_operand(b, "second")?;
    progress.check()?;

    progress.report(0.15, "loading into the kernel");
    let left = Solid::from_mesh(a)?;
    let right = Solid::from_mesh(b)?;
    progress.check()?;

    progress.report(0.4, "computing");
    let result = match operation.to_manifold() {
        BooleanOp::Union => Solid::union(&left, &right)?,
        BooleanOp::Difference => Solid::difference(&left, &right)?,
        BooleanOp::Intersection => Solid::intersection(&left, &right)?,
    };
    progress.check()?;

    progress.report(0.85, "collecting the result");
    let mesh = result.to_mesh()?;

    // An empty result is legitimate: subtracting a covering solid removes
    // everything. A non-empty result must be a closed solid.
    if !mesh.is_empty() {
        mesh.require_watertight()?;
    }

    progress.report(1.0, "done");
    Ok(mesh)
}

/// `a ∪ b`.
pub fn union(a: &Mesh, b: &Mesh, progress: &Progress) -> Result<Mesh> {
    apply(Operation::Union, a, b, progress)
}

/// `a \ b`.
pub fn difference(a: &Mesh, b: &Mesh, progress: &Progress) -> Result<Mesh> {
    apply(Operation::Difference, a, b, progress)
}

/// `a ∩ b`.
pub fn intersection(a: &Mesh, b: &Mesh, progress: &Progress) -> Result<Mesh> {
    apply(Operation::Intersection, a, b, progress)
}

fn validate_operand(mesh: &Mesh, which: &str) -> Result<()> {
    if mesh.is_empty() {
        return Err(GbError::InvalidMesh(format!(
            "the {which} boolean operand is empty"
        )));
    }
    mesh.require_watertight()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::{cube, cylinder};
    use gb_core::{CancelToken, DVec3, NoProgress};
    use std::sync::Arc;

    fn silent() -> Progress {
        Progress::silent()
    }

    /// A tessellated cylinder is an n-gon prism, slightly thinner than the
    /// analytic cylinder. The tests use this exact area so the expectation
    /// describes what the kernel is actually given.
    fn tessellated_disc_area(radius: f64, segments: u32) -> f64 {
        let n = segments as f64;
        0.5 * n * radius * radius * (std::f64::consts::TAU / n).sin()
    }

    #[test]
    fn difference_removes_the_expected_volume() {
        let block = cube(DVec3::splat(20.0));
        let bore = cylinder(4.0, 40.0, 128);
        let result = difference(&block, &bore, &silent()).expect("difference succeeds");

        let expected = 8000.0 - tessellated_disc_area(4.0, 128) * 20.0;
        assert!(
            (result.signed_volume() - expected).abs() < 1e-3,
            "volume {} vs expected {expected}",
            result.signed_volume()
        );
        assert!(result.is_watertight());
    }

    #[test]
    fn union_of_two_overlapping_blocks_matches_inclusion_exclusion() {
        let a = cube(DVec3::splat(10.0));
        let mut b = cube(DVec3::splat(10.0));
        // Shift b by half an edge along +X so the overlap is 5 x 10 x 10.
        b = translate(&b, DVec3::new(5.0, 0.0, 0.0));

        let result = union(&a, &b, &silent()).expect("union succeeds");
        assert!((result.signed_volume() - 1500.0).abs() < 1e-6);
        assert!(result.is_watertight());
    }

    #[test]
    fn intersection_keeps_only_the_overlap() {
        let a = cube(DVec3::splat(10.0));
        let b = translate(&cube(DVec3::splat(10.0)), DVec3::new(5.0, 0.0, 0.0));

        let result = intersection(&a, &b, &silent()).expect("intersection succeeds");
        assert!((result.signed_volume() - 500.0).abs() < 1e-6);
        assert!(result.is_watertight());
    }

    #[test]
    fn subtracting_a_disjoint_solid_returns_the_original_volume() {
        let a = cube(DVec3::splat(10.0));
        let far = translate(&cube(DVec3::splat(10.0)), DVec3::new(100.0, 0.0, 0.0));
        let result = difference(&a, &far, &silent()).expect("difference succeeds");
        assert!((result.signed_volume() - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn open_operand_is_rejected_before_the_kernel_runs() {
        let open = Mesh::new(vec![DVec3::ZERO, DVec3::X, DVec3::Y], vec![[0, 1, 2]])
            .expect("triangle is a valid mesh");

        let error = union(&open, &cube(DVec3::splat(10.0)), &silent())
            .expect_err("open operand must be refused");
        assert!(matches!(error, GbError::NotWatertight { .. }));
    }

    #[test]
    fn empty_operand_is_rejected() {
        let error = union(&Mesh::empty(), &cube(DVec3::splat(10.0)), &silent())
            .expect_err("empty operand must be refused");
        assert!(matches!(error, GbError::InvalidMesh(_)));
    }

    #[test]
    fn cancellation_stops_the_operation() {
        let token = CancelToken::new();
        token.cancel();
        let progress = Progress::new(token, Arc::new(NoProgress));

        let error = difference(
            &cube(DVec3::splat(10.0)),
            &cube(DVec3::splat(4.0)),
            &progress,
        )
        .expect_err("cancelled job must not produce a result");
        assert!(matches!(error, GbError::Cancelled));
    }

    /// Rigid translation of a mesh, standing in for the document transform that
    /// does not exist yet.
    fn translate(mesh: &Mesh, offset: DVec3) -> Mesh {
        let positions = mesh.positions().iter().map(|p| *p + offset).collect();
        Mesh::new(positions, mesh.triangles().to_vec()).expect("translated mesh stays valid")
    }
}
