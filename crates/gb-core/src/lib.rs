//! Shared primitives for every layer of Solid Builder.
//!
//! Rules this crate obeys, because the rest of the project depends on them:
//!
//! - No filesystem, network, GPU or UI dependencies. `gb-core` must stay
//!   usable from a headless test harness and from a wasm plugin host.
//! - The canonical length unit is the **millimetre** and the canonical up axis
//!   is **+Z**. Every importer converts on the way in, every exporter converts
//!   on the way out.
//! - All spatial math is `f64`. `f32` is reserved for rendering only.

pub mod error;
pub mod ids;
pub mod math;
pub mod mesh;
pub mod progress;
pub mod units;

pub use error::{GbError, Result};
pub use ids::EntityId;
pub use math::{Aabb, DMat3, DMat4, DQuat, DVec2, DVec3, EulerRot};
pub use mesh::{Mesh, ShadedMesh, TopologyReport};
pub use progress::{CancelToken, NoProgress, Progress, ProgressSink};
pub use units::{MM_PER_INCH, Unit, UpAxis};
