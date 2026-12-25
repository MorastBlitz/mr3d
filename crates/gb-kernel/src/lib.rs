//! The geometry kernel: everything that creates or combines solids.
//!
//! This crate is headless. It owns no state, never touches files or the GPU, and
//! takes a [`gb_core::Progress`] on every long operation so the UI can abort it.
//!
//! # Conventions
//!
//! - All lengths are millimetres, all primitives are centred on the origin with
//!   `+Z` up, so the caller positions them through a transform rather than a
//!   constructor argument.
//! - Every primitive is closed, manifold and outward-wound. The tests assert
//!   both watertightness and the analytic volume, which is how a flipped face
//!   gets caught instead of silently producing an inside-out solid.

pub mod csg;
mod distance;
pub mod edit;
pub mod emboss;
pub mod face;
pub mod primitives;
pub mod relief;
pub mod repair;
pub mod shapes;

pub use csg::{Operation, apply, difference, intersection, union};
pub use edit::{combine, extrude_down, hollow, simplify, smooth, split};
pub use emboss::{Emboss, Projection, emboss, emboss_outline, raycast};
pub use face::{Face, Snapped, flat_face};
pub use primitives::{cone, cube, cylinder, hexagon, pyramid, sphere, tetrahedron, torus, wedge};
pub use relief::{relief, trace};
pub use repair::{boundary_loops, fill_holes, unify_normals};
pub use shapes::Shape;
