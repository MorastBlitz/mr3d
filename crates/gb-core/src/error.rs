//! The single error type that crosses layer boundaries.
//!
//! Variants carry the numbers a caller needs to react (how many open edges)
//! rather than only a formatted string, because the UI surfaces these to the
//! user and the repair tools branch on them.

use thiserror::Error;

/// Convenience alias used throughout the project.
pub type Result<T> = std::result::Result<T, GbError>;

#[derive(Debug, Error)]
pub enum GbError {
    /// A mesh violated its construction invariants (bad index, non-finite
    /// coordinate, empty triangle list with vertices present, ...).
    #[error("invalid mesh: {0}")]
    InvalidMesh(String),

    /// The operation needs a closed, manifold input and the input was not.
    #[error(
        "mesh is not watertight: {open_edges} open edges, {non_manifold_edges} non-manifold edges"
    )]
    NotWatertight {
        open_edges: usize,
        non_manifold_edges: usize,
    },

    /// A geometric operation ran to completion but produced an unusable result.
    #[error("geometry operation failed: {0}")]
    OperationFailed(String),

    /// Input bytes did not parse as the format they claimed to be.
    #[error("file format error: {0}")]
    Format(String),

    /// The caller cancelled the operation through its [`CancelToken`].
    ///
    /// [`CancelToken`]: crate::progress::CancelToken
    #[error("operation was cancelled")]
    Cancelled,
}
