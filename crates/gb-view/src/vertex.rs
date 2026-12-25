//! The GPU vertex format.
//!
//! Deliberately lean at 24 bytes: position plus normal, indexed. A barycentric
//! wireframe would need per-triangle vertices (no sharing), which for a
//! million-triangle model is 108 MB instead of 12 MB. Wireframe stays out of the
//! solid pass and will arrive as an optional edge buffer instead.

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SurfaceVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
}

impl SurfaceVertex {
    /// Vertex layout for position and normal.
    pub const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];

    pub const fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBUTES,
        }
    }
}
