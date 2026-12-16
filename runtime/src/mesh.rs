//! GPU resident offscreen rendering for regular surface grids.
use crate::{ColorTarget, DeviceOwner, Resident, Runtime};
use std::{ops::Deref, sync::Arc};
use viz_lang_compiler::{Diagnostic, Grid, VizResult};
use wgpu::util::DeviceExt;

pub(crate) fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_GPU_RUNTIME", message)
}

pub struct Surface {
    target: ColorTarget,
    owner: Arc<DeviceOwner>,
    pub width: u32,
    pub height: u32,
    bounds: wgpu::Buffer,
    view: wgpu::TextureView,
    multisample: wgpu::TextureView,
    depth: wgpu::TextureView,
    draw: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    vertices: u32,
    pipeline: wgpu::RenderPipeline,
}
impl Deref for Surface {
    type Target = ColorTarget;

    fn deref(&self) -> &Self::Target {
        &self.target
    }
}

pub(crate) struct Pipelines {
    pub(crate) bounds: wgpu::ComputePipeline,
    pub(crate) merge: wgpu::ComputePipeline,
    draw: wgpu::RenderPipeline,
}

impl Runtime {
    /// Render projected positions directly from resident storage into an offscreen color texture.
    pub fn surface(
        &self,
        resident: &Resident,
        grid: &Grid,
        width: u32,
        height: u32,
        yaw: f32,
        pitch: f32,
    ) -> VizResult<Surface> {
        if width == 0
            || height == 0
            || grid.width < 2
            || grid.height < 2
            || grid.width.checked_mul(grid.height) != Some(grid.points)
            || grid.points > viz_lang_compiler::webgpu::MAX_GPU_PAIRS
            || grid.triangles != 2 * (grid.width - 1) * (grid.height - 1)
            || resident.rows != grid.points
            || resident.marks != 1
            || resident.precision != viz_lang_compiler::Precision::F32
            || width.max(height) > self.device_handle().limits().max_texture_dimension_2d
            || !yaw.is_finite()
            || !pitch.is_finite()
        {
            return Err(error(
                "invalid surface dimensions, grid, or resident positions",
            ));
        }
        let geometry = Geometry {
            uniforms: [
                grid.width as u32,
                grid.height as u32,
                grid.wire_step as u32,
                0,
            ],
            vertices: (grid.triangles * 3) as u32,
            trace: false,
        };
        self.render_geometry(resident, geometry, [width, height], [yaw, pitch])
    }

    /// Render a checked resident plan without mapping its coordinates.
    pub fn render_plan(
        &self,
        resident: &Resident,
        plan: &viz_lang_compiler::DevicePlan,
        size: [u32; 2],
        angles: [f32; 2],
    ) -> VizResult<Surface> {
        if resident.precision != plan.precision
            || resident.marks != 1
            || resident.rows != plan.rows
            || !plan.resident
        {
            return Err(error("resident storage and requested plan differ"));
        }
        if plan.links.is_some() {
            return Err(error("linked plans require render_linked_plan"));
        }
        let [width, height] = size;
        let [yaw, pitch] = angles;
        if let Some(grid) = &plan.grid {
            return self.surface(resident, grid, width, height, yaw, pitch);
        }
        let trace = plan
            .trace
            .as_ref()
            .ok_or_else(|| error("missing resident geometry"))?;
        if trace.points != resident.rows
            || trace.points > viz_lang_compiler::webgpu::MAX_GPU_PAIRS
            || width < 128
            || height < 128
            || width.max(height) > self.device_handle().limits().max_texture_dimension_2d
            || !yaw.is_finite()
            || !pitch.is_finite()
        {
            return Err(error("invalid trace dimensions or camera"));
        }
        self.render_geometry(
            resident,
            Geometry {
                uniforms: trace.uniforms(),
                vertices: trace.points as u32 * 6,
                trace: true,
            },
            size,
            angles,
        )
    }
    fn render_geometry(
        &self,
        resident: &Resident,
        geometry: Geometry,
        [width, height]: [u32; 2],
        [yaw, pitch]: [f32; 2],
    ) -> VizResult<Surface> {
        resident.backing.validate_owner(self)?;
        if (resident.rows as u64).checked_mul(16) != Some(resident.byte_len)
            || resident.byte_len != resident.buffer.size()
        {
            return Err(error("resident geometry shape does not match its buffer"));
        }
        let device = self.device_handle();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let count = 4;
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viz-lang surface color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color.create_view(&Default::default());
        let render_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viz-lang surface multisample"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: count,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let render_view = render_color.create_view(&Default::default());
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viz-lang surface depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: count,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24Plus,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let tiles = resident.rows.div_ceil(256).clamp(1, 256) as u32;
        let index = if !geometry.trace {
            0
        } else if resident.precision == viz_lang_compiler::Precision::I32 {
            2
        } else {
            1
        };
        let programs = self.mesh_pipelines[index].get_or_init(|| {
            Pipelines::new(device, format, count, geometry.trace, resident.precision)
        });
        let bounds_pipeline = &programs.bounds;
        let pipeline = &programs.draw;
        let bounds = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viz-lang surface bounds"),
            size: u64::from(tiles) * 32,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("viz-lang bounds bindings"),
            layout: &bounds_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: resident.buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bounds.as_entire_binding(),
                },
            ],
        });
        let mut colors = [[0f32; 4]; 8];
        for (i, h) in [
            "202D85", "A6E6DB", "D99E73", "DE4500", "161E4A", "D5DBD8", "F7F6F1", "4D5870",
        ]
        .iter()
        .enumerate()
        {
            for j in 0..3 {
                colors[i][j] = u8::from_str_radix(&h[j * 2..j * 2 + 2], 16).unwrap() as f32 / 255.0;
            }
            colors[i][3] = 1.0;
        }
        let scale = (width as f32 / 3.36).min(height as f32 / 2.94);
        let data = SurfaceUniform {
            viewport: [width as f32, height as f32, scale, 0.0],
            rotation: [yaw.cos(), yaw.sin(), pitch.cos(), pitch.sin()],
            palette: colors,
            grid: geometry.uniforms,
        };
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("viz-lang surface view"),
            contents: bytemuck::bytes_of(&data),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let layout = pipeline.get_bind_group_layout(0);
        let draw_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("viz-lang surface bindings"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: resident.buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bounds.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("viz-lang surface encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("viz-lang surface bounds"),
                timestamp_writes: None,
            });
            pass.set_pipeline(bounds_pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups(tiles, 1, 1);
        }
        if tiles > 1 {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("viz-lang merge domains"),
                layout: &programs.merge.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bounds.as_entire_binding(),
                }],
            });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("viz-lang merge domains"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&programs.merge);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        let surface = Surface {
            target: ColorTarget { color },
            owner: self.owner.clone(),
            width,
            height,
            bounds,
            view: color_view,
            multisample: render_view,
            depth: depth.create_view(&Default::default()),
            draw: draw_bg,
            uniform,
            vertices: geometry.vertices,
            pipeline: pipeline.clone(),
        };
        self.encode_frame(&surface, &mut encoder);
        self.queue_handle().submit(Some(encoder.finish()));
        Ok(surface)
    }

    /// Camera-only changes need a 16 byte uniform update. Bindings, domain,
    /// mesh, multisampling and depth attachments stay on the device.
    pub fn redraw_surface(&self, surface: &Surface, yaw: f32, pitch: f32) -> VizResult<()> {
        self.validate_surface_owner(surface)?;
        if !yaw.is_finite() || !pitch.is_finite() {
            return Err(error("invalid camera or uninitialized surface"));
        }
        let rotation = [yaw.cos(), yaw.sin(), pitch.cos(), pitch.sin()];
        self.queue_handle()
            .write_buffer(&surface.uniform, 16, bytemuck::cast_slice(&rotation));
        let mut encoder =
            self.device_handle()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("viz-lang camera"),
                });
        self.encode_frame(surface, &mut encoder);
        self.queue_handle().submit(Some(encoder.finish()));
        Ok(())
    }

    fn encode_frame(&self, surface: &Surface, encoder: &mut wgpu::CommandEncoder) {
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viz-lang surface render"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &surface.multisample,
                    depth_slice: None,
                    resolve_target: Some(&surface.view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 247.0 / 255.0,
                            g: 246.0 / 255.0,
                            b: 241.0 / 255.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &surface.depth,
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
            pass.set_pipeline(&surface.pipeline);
            pass.set_bind_group(0, &surface.draw, &[]);
            pass.draw(0..surface.vertices, 0..1);
        }
    }
    /// Optional 32-byte status and label request, after drawing.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn surface_domain(&self, surface: &Surface) -> VizResult<[[f32; 2]; 3]> {
        self.validate_surface_owner(surface)?;
        let records: [[u32; 4]; 2] = self.read_words(&surface.bounds, 8, |words| {
            [
                words[..4].try_into().unwrap(),
                words[4..].try_into().unwrap(),
            ]
        })?;
        if f32::from_bits(records[1][3]) > 0.0 || f32::from_bits(records[0][3]) < 1.0 {
            return Err(error("GPU arithmetic guard failed or surface is empty"));
        }
        Ok(std::array::from_fn(|i| {
            [f32::from_bits(records[0][i]), f32::from_bits(records[1][i])]
        }))
    }

    /// Explicit native final-pixel readback, with WebGPU row padding removed.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_rgba(&self, surface: &Surface) -> VizResult<Vec<u8>> {
        self.validate_surface_owner(surface)?;
        self.read_texture_rgba(&surface.color)
    }

    fn validate_surface_owner(&self, surface: &Surface) -> VizResult<()> {
        if !Arc::ptr_eq(&self.owner, &surface.owner) {
            return Err(error("surface belongs to a different runtime device"));
        }
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn read_texture_rgba(&self, color: &wgpu::Texture) -> VizResult<Vec<u8>> {
        use std::sync::mpsc;
        let row = color.width() as u64 * 4;
        let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64;
        let staging = self.device_handle().create_buffer(&wgpu::BufferDescriptor {
            label: Some("viz-lang pixels"),
            size: padded * color.height() as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc =
            self.device_handle()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("viz-lang pixel copy"),
                });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded as u32),
                    rows_per_image: Some(color.height()),
                },
            },
            wgpu::Extent3d {
                width: color.width(),
                height: color.height(),
                depth_or_array_layers: 1,
            },
        );
        self.queue_handle().submit(Some(enc.finish()));
        let slice = staging.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device_handle()
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .map_err(|e| error(format!("GPU poll failed: {e}")))?;
        rx.recv()
            .map_err(|e| error(format!("GPU map callback failed: {e}")))?
            .map_err(|e| error(format!("GPU map failed: {e}")))?;
        let mapped = slice.get_mapped_range();
        let mut out = Vec::with_capacity((row * color.height() as u64) as usize);
        for y in 0..color.height() as usize {
            let start = y * padded as usize;
            out.extend_from_slice(&mapped[start..start + row as usize]);
        }
        Ok(out)
    }
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SurfaceUniform {
    viewport: [f32; 4],
    rotation: [f32; 4],
    palette: [[f32; 4]; 8],
    grid: [u32; 4],
}

struct Geometry {
    uniforms: [u32; 4],
    vertices: u32,
    trace: bool,
}
impl Pipelines {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        count: u32,
        trace: bool,
        precision: viz_lang_compiler::Precision,
    ) -> Self {
        let bounds_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viz-lang surface bounds"),
            source: wgpu::ShaderSource::Wgsl(viz_lang_compiler::bounds_shader(precision)),
        });
        let bounds_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("viz-lang surface bounds pipeline"),
            layout: None,
            module: &bounds_shader,
            entry_point: Some("bounds"),
            compilation_options: Default::default(),
            cache: None,
        });

        let merge = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("viz-lang merge pipeline"),
            layout: None,
            module: &bounds_shader,
            entry_point: Some("merge_bounds"),
            compilation_options: Default::default(),
            cache: None,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viz-lang surface shader"),
            source: wgpu::ShaderSource::Wgsl(if trace {
                viz_lang_compiler::trace_shader(precision)
            } else {
                viz_lang_compiler::SURFACE_WGSL.into()
            }),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("viz-lang surface pipeline"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("surface"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("pigment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });

        Self {
            bounds: bounds_pipeline,
            merge,
            draw: pipeline,
        }
    }
}
