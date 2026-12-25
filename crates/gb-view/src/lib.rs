//! The 3D viewport.
//!
//! Design decisions that come from measurements, not taste:
//!
//! - **The scene renders offscreen** into its own color and depth targets.
//!   `egui_wgpu::CallbackTrait::paint` draws into egui's own render pass, and
//!   that pass has no depth attachment, so depth-tested geometry cannot go there
//!   at all. The rendered image is handed to egui as a native texture, and the
//!   same targets will later serve as an ID buffer for GPU picking.
//! - **One GPU buffer per mesh, per-instance transforms.** Vertex data is
//!   uploaded once; moving an object rewrites its 80-byte instance record.
//!   Baking transforms into vertices would mean re-uploading a million-triangle
//!   buffer on every mouse move.
//! - **No barycentric wireframe in the solid pass.** It requires unshared
//!   per-corner vertices, which costs 108 MB for a million-triangle model
//!   instead of 12 MB. Wireframe will arrive as an optional edge buffer that is
//!   only uploaded while it is switched on.
//!
//! Geometry arrives as `f64` [`gb_core::Mesh`] and is narrowed to `f32` exactly
//! here, at the render boundary. Nothing above this crate sees `f32`.

pub mod camera;
pub mod grid;
pub mod renderer;
pub mod vertex;

pub use camera::Camera;
pub use renderer::{
    COLOR_FORMAT, DEPTH_FORMAT, Display, DrawInstance, MeshHandle, RenderSettings, SceneRenderer,
};
pub use vertex::SurfaceVertex;
