//! Offscreen scene renderer.
//!
//! Ownership model: meshes are uploaded once and identified by a
//! [`MeshHandle`]; object placement lives in an instance buffer that is cheap to
//! rewrite. Dragging an object therefore rewrites 96 bytes, not a mesh.
//!
//! # Picking
//!
//! Every frame renders the scene twice: once for the eye, and once into an
//! `R32Uint` id target where each object writes its own index. [`SceneRenderer::pick`]
//! reads one texel of that target back, so selection is decided by the GPU's
//! depth test instead of by CPU ray casting against every triangle.

use bytemuck::{Pod, Zeroable};
use gb_core::{DMat4, Mesh};
use wgpu::util::DeviceExt;

use crate::camera::Camera;
use crate::grid;
use crate::vertex::SurfaceVertex;

pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// One unsigned integer per pixel: `0` means "nothing here".
pub const ID_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// Half the side of the grid and the floor, in millimetres.
const GRID_HALF: f32 = 200.0;
const GRID_COLOR: [f32; 4] = [0.26, 0.28, 0.32, 1.0];
/// The grid is scenery, not an object, so it never receives an id.
const NO_ID: [u32; 4] = [0; 4];

/// Faces whose normals differ by less than this share smoothed vertex normals.
///
/// A 96-segment cylinder bends by under 4 degrees per segment, so it stays
/// smooth, while the 90-degree edge of a box stays sharp.
const CREASE_ANGLE_DEGREES: f64 = 35.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    camera_position: [f32; 4],
    light_direction: [f32; 4],
    floor: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct InstanceRaw {
    model: [[f32; 4]; 4],
    color: [f32; 4],
    /// `x` holds the picking id; the rest is padding for 16-byte alignment.
    id: [u32; 4],
}

impl InstanceRaw {
    /// Locations 2..=7 continue after the two per-vertex attributes.
    const ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
        2 => Float32x4,
        3 => Float32x4,
        4 => Float32x4,
        5 => Float32x4,
        6 => Float32x4,
        7 => Uint32x4
    ];

    fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

const INSTANCE_STRIDE: u64 = std::mem::size_of::<InstanceRaw>() as u64;

/// Identifies an uploaded mesh inside a [`SceneRenderer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MeshHandle(usize);

/// One object to draw.
#[derive(Clone, Copy, Debug)]
pub struct DrawInstance {
    pub mesh: MeshHandle,
    pub transform: DMat4,
    pub color: [f32; 3],
}

/// How surfaces are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Display {
    #[default]
    Solid,
    /// Triangle edges only.
    Wireframe,
    /// See-through surfaces, to show what lies inside or behind.
    XRay,
}

/// Display options that do not change geometry.
#[derive(Clone, Copy, Debug)]
pub struct RenderSettings {
    pub show_grid: bool,
    pub background: [f32; 3],
    pub grid_color: [f32; 4],
    pub display: Display,
    /// Blend the shading across the facets of curved surfaces. Takes effect
    /// for meshes uploaded afterwards.
    pub smooth: bool,
    /// Colour of the floor that shadows and reflections lie on.
    pub floor: [f32; 3],
    pub shadows: bool,
    pub reflections: bool,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            show_grid: true,
            background: [0.05, 0.06, 0.08],
            grid_color: GRID_COLOR,
            display: Display::Solid,
            smooth: true,
            floor: [0.08, 0.09, 0.11],
            shadows: false,
            reflections: false,
        }
    }
}

struct MeshBuffers {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    index_count: u32,
    /// Line list of the triangle edges.
    edges: wgpu::Buffer,
    edge_count: u32,
}

struct Targets {
    width: u32,
    height: u32,
    color: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    id_color: wgpu::Texture,
    id_view: wgpu::TextureView,
    id_depth_view: wgpu::TextureView,
}

pub struct SceneRenderer {
    surface_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    xray_pipeline: wgpu::RenderPipeline,
    id_pipeline: wgpu::RenderPipeline,
    globals_buffer: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,

    meshes: Vec<Option<MeshBuffers>>,

    instance_buffer: wgpu::Buffer,
    instance_capacity: usize,
    draw_meshes: Vec<MeshHandle>,

    grid_buffer: wgpu::Buffer,
    grid_vertex_count: u32,
    floor_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    mirror_pipeline: wgpu::RenderPipeline,
    floor_buffer: wgpu::Buffer,

    settings: RenderSettings,
    targets: Option<Targets>,
}

impl SceneRenderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        // An explicit pipeline layout, shared by all pipelines, so the single
        // globals bind group is valid for every one of them.
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene pipeline layout"),
            // wgpu 30 replaced push constants with immediates and made each
            // bind group slot optional.
            bind_group_layouts: &[Some(&globals_layout)],
            immediate_size: 0,
        });

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });

        let vertex_layouts = [SurfaceVertex::layout(), InstanceRaw::layout()];

        let surface_pipeline = Self::create_pipeline(
            device,
            &pipeline_layout,
            &shader,
            &vertex_layouts,
            "fs_surface",
            COLOR_FORMAT,
            wgpu::PrimitiveTopology::TriangleList,
            true,
        );
        let line_pipeline = Self::create_pipeline(
            device,
            &pipeline_layout,
            &shader,
            &vertex_layouts,
            "fs_line",
            COLOR_FORMAT,
            wgpu::PrimitiveTopology::LineList,
            false,
        );
        let xray_pipeline = Self::create_pipeline(
            device,
            &pipeline_layout,
            &shader,
            &vertex_layouts,
            "fs_xray",
            COLOR_FORMAT,
            wgpu::PrimitiveTopology::TriangleList,
            false,
        );
        let id_pipeline = Self::create_pipeline(
            device,
            &pipeline_layout,
            &shader,
            &vertex_layouts,
            "fs_id",
            ID_FORMAT,
            wgpu::PrimitiveTopology::TriangleList,
            true,
        );

        let extra = |entry: &str, write_depth: bool| {
            Self::create_pipeline(
                device,
                &pipeline_layout,
                &shader,
                &vertex_layouts,
                entry,
                COLOR_FORMAT,
                wgpu::PrimitiveTopology::TriangleList,
                write_depth,
            )
        };
        let floor_pipeline = extra("fs_floor", false);
        let shadow_pipeline = extra("fs_shadow", false);
        let mirror_pipeline = extra("fs_mirror", true);
        let corner = |x: f32, y: f32| SurfaceVertex {
            position: [x * GRID_HALF, y * GRID_HALF, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let floor = [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ];
        let floor_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("floor"),
            contents: bytemuck::cast_slice(&floor),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let grid_vertices = grid::build(GRID_HALF, 10.0);
        let grid_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("grid"),
            contents: bytemuck::cast_slice(&grid_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        // Start with room for the grid instance plus a few objects.
        let initial_capacity = 16;
        let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: initial_capacity as u64 * INSTANCE_STRIDE,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            surface_pipeline,
            line_pipeline,
            xray_pipeline,
            id_pipeline,
            globals_buffer,
            globals_bind_group,
            meshes: Vec::new(),
            instance_buffer,
            instance_capacity: initial_capacity,
            draw_meshes: Vec::new(),
            grid_buffer,
            grid_vertex_count: grid_vertices.len() as u32,
            floor_pipeline,
            shadow_pipeline,
            mirror_pipeline,
            floor_buffer,
            settings: RenderSettings::default(),
            targets: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn create_pipeline(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        vertex_layouts: &[wgpu::VertexBufferLayout<'_>; 2],
        fragment_entry: &str,
        target_format: wgpu::TextureFormat,
        topology: wgpu::PrimitiveTopology,
        write_depth: bool,
    ) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(fragment_entry),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(match fragment_entry {
                    "fs_shadow" => "vs_shadow",
                    "fs_mirror" => "vs_mirror",
                    _ => "vs_main",
                }),
                compilation_options: Default::default(),
                buffers: &[
                    Some(vertex_layouts[0].clone()),
                    Some(vertex_layouts[1].clone()),
                ],
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(fragment_entry),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    // Only the see-through surfaces mix with what is there.
                    blend: matches!(fragment_entry, "fs_xray" | "fs_mirror")
                        .then_some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology,
                cull_mode: (fragment_entry == "fs_mirror").then_some(wgpu::Face::Front),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(write_depth),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    }

    pub fn settings_mut(&mut self) -> &mut RenderSettings {
        &mut self.settings
    }

    /// Uploads a mesh and returns a handle for it.
    ///
    /// Vertex normals are computed here rather than stored in the mesh, because
    /// they are a rendering concern and recomputing them after every edit is
    /// cheaper than keeping them in sync through the kernel.
    pub fn upload_mesh(&mut self, device: &wgpu::Device, mesh: &Mesh) -> MeshHandle {
        // Crease-aware shading: hard edges keep their own normals, tessellated
        // curves stay smooth. Positions therefore repeat across hard edges,
        // which is why this happens at the render boundary and not in the mesh.
        let crease = if self.settings.smooth {
            CREASE_ANGLE_DEGREES
        } else {
            0.0
        };
        let shaded = mesh.shaded(crease);

        let vertices: Vec<SurfaceVertex> = shaded
            .positions
            .iter()
            .zip(&shaded.normals)
            .map(|(position, normal)| SurfaceVertex {
                position: [position.x as f32, position.y as f32, position.z as f32],
                normal: [normal.x as f32, normal.y as f32, normal.z as f32],
            })
            .collect();

        let indices = shaded.indices;

        // An empty buffer cannot be created; keep a placeholder so the handle
        // stays valid and the draw is simply skipped.
        let (vertex, index, index_count) = if vertices.is_empty() || indices.is_empty() {
            let placeholder = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("empty mesh"),
                size: 4,
                usage: wgpu::BufferUsages::VERTEX,
                mapped_at_creation: false,
            });
            (
                placeholder,
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("empty indices"),
                    size: 4,
                    usage: wgpu::BufferUsages::INDEX,
                    mapped_at_creation: false,
                }),
                0,
            )
        } else {
            (
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("mesh vertices"),
                    contents: bytemuck::cast_slice(&vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("mesh indices"),
                    contents: bytemuck::cast_slice(&indices),
                    usage: wgpu::BufferUsages::INDEX,
                }),
                indices.len() as u32,
            )
        };

        let mut seen = std::collections::HashSet::new();
        let mut lines: Vec<u32> = Vec::new();
        if index_count > 0 {
            for triangle in indices.chunks_exact(3) {
                for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                    let (a, b) = (triangle[a], triangle[b]);
                    if seen.insert((a.min(b), a.max(b))) {
                        lines.extend([a, b]);
                    }
                }
            }
        }
        let edge_count = lines.len() as u32;
        if lines.is_empty() {
            lines.extend([0, 0]);
        }
        let edges = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh edges"),
            contents: bytemuck::cast_slice(&lines),
            usage: wgpu::BufferUsages::INDEX,
        });

        let buffers = MeshBuffers {
            vertex,
            index,
            index_count,
            edges,
            edge_count,
        };

        // Reuse a released slot when there is one.
        if let Some(slot) = self.meshes.iter().position(|entry| entry.is_none()) {
            self.meshes[slot] = Some(buffers);
            MeshHandle(slot)
        } else {
            self.meshes.push(Some(buffers));
            MeshHandle(self.meshes.len() - 1)
        }
    }

    /// Frees the GPU buffers behind a handle.
    pub fn release_mesh(&mut self, handle: MeshHandle) {
        if let Some(slot) = self.meshes.get_mut(handle.0) {
            *slot = None;
        }
    }

    /// Replaces the draw list. Cheap: only instance data is rewritten.
    ///
    /// Picking ids are derived from the position in this list, so
    /// [`SceneRenderer::pick`] returns an index into `instances`.
    pub fn set_instances(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        instances: &[DrawInstance],
    ) {
        let required = instances.len() + 1;
        if required > self.instance_capacity {
            let capacity = required.next_power_of_two();
            self.instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("instances"),
                size: capacity as u64 * INSTANCE_STRIDE,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.instance_capacity = capacity;
        }

        let mut data = Vec::with_capacity(required);
        // Slot 0 is reserved for the grid, which is drawn with the line pipeline.
        data.push(InstanceRaw {
            model: DMat4::IDENTITY.as_mat4().to_cols_array_2d(),
            color: self.settings.grid_color,
            id: NO_ID,
        });

        self.draw_meshes.clear();
        for (index, instance) in instances.iter().enumerate() {
            let [r, g, b] = instance.color;
            data.push(InstanceRaw {
                model: instance.transform.as_mat4().to_cols_array_2d(),
                color: [r, g, b, 1.0],
                // Ids are one-based so that 0 can mean "nothing here".
                id: [(index as u32) + 1, 0, 0, 0],
            });
            self.draw_meshes.push(instance.mesh);
        }

        queue.write_buffer(&self.instance_buffer, 0, bytemuck::cast_slice(&data));
    }

    /// Replaces the reference grid geometry.
    pub fn set_grid(&mut self, device: &wgpu::Device, half_extent: f32, spacing: f32) {
        let vertices = grid::build(half_extent, spacing);
        self.grid_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("grid"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        self.grid_vertex_count = vertices.len() as u32;
    }

    /// Renders into the offscreen targets, resizing them if needed.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        camera: &Camera,
    ) {
        self.ensure_targets(device, width, height);
        let targets = self.targets.as_ref().expect("targets just ensured");

        let eye = camera.eye();
        let aspect = targets.width as f32 / targets.height as f32;
        let globals = Globals {
            view_proj: camera.view_proj(aspect).to_cols_array_2d(),
            camera_position: [eye.x, eye.y, eye.z, 1.0],
            // Fixed key light from the upper left; directional lighting that
            // follows the camera makes shape judgement harder.
            light_direction: [-0.42, 0.78, 0.46, 0.0],
            floor: [
                self.settings.floor[0],
                self.settings.floor[1],
                self.settings.floor[2],
                1.0,
            ],
        };
        queue.write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        let background = self.settings.background;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("scene encoder"),
        });

        // Floor effects only make sense for solid bodies seen from above.
        let solid = self.settings.display == Display::Solid && eye.z > 0.0;
        let shadows = self.settings.shadows && solid;
        let reflections = self.settings.reflections && solid;
        let floor = shadows || reflections;

        // Pass 0: what lies on the floor. It has its own depth, because a
        // reflection sits below the floor and must not hide anything later.
        if floor {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("floor pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: background[0] as f64,
                            g: background[1] as f64,
                            b: background[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_pipeline(&self.floor_pipeline);
            pass.set_vertex_buffer(0, self.floor_buffer.slice(..));
            pass.set_vertex_buffer(1, self.instance_buffer.slice(0..INSTANCE_STRIDE));
            pass.draw(0..6, 0..1);

            if shadows {
                pass.set_pipeline(&self.shadow_pipeline);
                self.draw_bodies(&mut pass, false);
            }
            if reflections {
                pass.set_pipeline(&self.mirror_pipeline);
                self.draw_bodies(&mut pass, false);
            }
        }

        // Pass 1: what the user sees.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // Keeps the floor drawn before, if there is one.
                        load: if floor {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(wgpu::Color {
                                r: background[0] as f64,
                                g: background[1] as f64,
                                b: background[2] as f64,
                                a: 1.0,
                            })
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            pass.set_bind_group(0, &self.globals_bind_group, &[]);

            if self.settings.show_grid {
                pass.set_pipeline(&self.line_pipeline);
                pass.set_vertex_buffer(0, self.grid_buffer.slice(..));
                pass.set_vertex_buffer(1, self.instance_buffer.slice(0..INSTANCE_STRIDE));
                pass.draw(0..self.grid_vertex_count, 0..1);
            }

            let display = self.settings.display;
            pass.set_pipeline(match display {
                Display::Solid => &self.surface_pipeline,
                Display::Wireframe => &self.line_pipeline,
                Display::XRay => &self.xray_pipeline,
            });
            self.draw_bodies(&mut pass, display == Display::Wireframe);
        }

        // Pass 2: the id target that picking reads back. Depth test decides
        // which object is frontmost, so no CPU ray casting is involved.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("id pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.id_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.id_depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_pipeline(&self.id_pipeline);

            self.draw_bodies(&mut pass, false);
        }

        queue.submit([encoder.finish()]);
    }

    /// Draws every body with the current pipeline: its triangles, or its edges.
    fn draw_bodies(&self, pass: &mut wgpu::RenderPass<'_>, edges: bool) {
        for (index, handle) in self.draw_meshes.iter().enumerate() {
            let Some(buffers) = self.meshes.get(handle.0).and_then(Option::as_ref) else {
                continue;
            };
            if buffers.index_count == 0 {
                continue;
            }

            let offset = (index as u64 + 1) * INSTANCE_STRIDE;
            pass.set_vertex_buffer(0, buffers.vertex.slice(..));
            pass.set_vertex_buffer(
                1,
                self.instance_buffer.slice(offset..offset + INSTANCE_STRIDE),
            );
            let (indices, count) = if edges {
                (&buffers.edges, buffers.edge_count)
            } else {
                (&buffers.index, buffers.index_count)
            };
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..count, 0, 0..1);
        }
    }

    /// Reads back the object under one viewport pixel.
    ///
    /// Returns the index into the most recent [`SceneRenderer::set_instances`]
    /// list, or `None` for background and grid.
    ///
    /// This synchronises with the GPU, which is fine for a click but too slow
    /// for a per-frame hover highlight; hovering needs an asynchronous readback
    /// ring instead.
    pub fn pick(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        x: u32,
        y: u32,
    ) -> Option<usize> {
        let targets = self.targets.as_ref()?;
        if x >= targets.width || y >= targets.height {
            return None;
        }

        // Even a single texel needs the aligned row pitch of a buffer copy.
        const ROW_PITCH: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pick readback"),
            size: u64::from(ROW_PITCH),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("pick encoder"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &targets.id_color,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ROW_PITCH),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);

        let slice = buffer.slice(0..4);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        let _ = device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });
        receiver.recv().ok()?.ok()?;

        let data = slice.get_mapped_range().ok()?;
        let id = u32::from_ne_bytes([data[0], data[1], data[2], data[3]]);
        drop(data);
        buffer.unmap();

        (id != 0).then(|| (id - 1) as usize)
    }

    /// True once a frame has been rendered, i.e. [`SceneRenderer::color_view`]
    /// returns a usable texture.
    pub fn is_ready(&self) -> bool {
        self.targets.is_some()
    }

    pub fn color_view(&self) -> Option<&wgpu::TextureView> {
        self.targets.as_ref().map(|targets| &targets.color_view)
    }

    /// The color target itself, for readback.
    ///
    /// The `--screenshot` self-check uses this to prove what was actually
    /// drawn, instead of trusting that "the window did not crash".
    pub fn color_texture(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().map(|targets| &targets.color)
    }

    pub fn size(&self) -> Option<(u32, u32)> {
        self.targets
            .as_ref()
            .map(|targets| (targets.width, targets.height))
    }

    fn ensure_targets(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);

        if let Some(targets) = &self.targets {
            if targets.width == width && targets.height == height {
                return;
            }
        }

        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };

        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport color"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR_FORMAT,
            // COPY_SRC is what makes offscreen verification and screenshots
            // possible at all.
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport depth"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });

        let id_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport ids"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: ID_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        let id_depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport id depth"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });

        self.targets = Some(Targets {
            width,
            height,
            color_view: color.create_view(&wgpu::TextureViewDescriptor::default()),
            depth_view: depth.create_view(&wgpu::TextureViewDescriptor::default()),
            id_view: id_color.create_view(&wgpu::TextureViewDescriptor::default()),
            id_depth_view: id_depth.create_view(&wgpu::TextureViewDescriptor::default()),
            color,
            id_color,
        });
    }
}
