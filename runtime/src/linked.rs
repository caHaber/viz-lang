//! Native resident linked scatter, projection, and histogram rendering.
use crate::{Resident, Runtime, error};
use viz_lang_compiler::{DevicePlan, VizResult};
use wgpu::util::DeviceExt;

pub struct LinkedSurface {
    pub color: wgpu::Texture,
    pub width: u32,
    pub height: u32,
    view: wgpu::TextureView,
    uniform: wgpu::Buffer,
    counters: wgpu::Buffer,
    groups: wgpu::BindGroup,
    bars_groups: wgpu::BindGroup,
    compute_groups: wgpu::BindGroup,
    compute: wgpu::ComputePipeline,
    particles: wgpu::RenderPipeline,
    bars: wgpu::RenderPipeline,
    vertices: u32,
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Settings {
    viewport: [f32; 4],
    rotation: [f32; 4],
    palette: [[f32; 4]; 8],
    axes: [u32; 4],
    brush: [f32; 4],
    slice: [f32; 4],
    main: [f32; 4],
    plane: [f32; 4],
    bars: [f32; 4],
}
impl Runtime {
    /// Build native linked views directly from resident GPU positions.
    pub fn render_linked_plan(
        &self,
        resident: &Resident,
        plan: &DevicePlan,
        size: [u32; 2],
        angles: [f32; 2],
    ) -> VizResult<LinkedSurface> {
        let links = plan
            .links
            .as_ref()
            .ok_or_else(|| error("plan has no linked views"))?;
        let [w, h] = size;
        if !plan.resident
            || resident.rows != plan.rows
            || resident.marks != 1
            || resident.precision != viz_lang_compiler::Precision::F32
            || w < 128
            || h < 128
            || w.max(h) > self.device.limits().max_texture_dimension_2d
            || angles.iter().any(|x| !x.is_finite())
            || resident.rows > viz_lang_compiler::webgpu::MAX_GPU_PAIRS
        {
            return Err(error("invalid linked resident plan or viewport"));
        }
        let count = resident.rows.div_ceil(256).clamp(1, 256) as u32;
        let pipe = self.mesh_pipelines[1].get_or_init(|| {
            super::mesh::Pipelines::new(
                &self.device,
                wgpu::TextureFormat::Rgba8Unorm,
                1,
                true,
                viz_lang_compiler::Precision::F32,
            )
        });
        let domain = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("linked domain"),
            size: u64::from(count) * 32,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("linked bounds"),
            layout: &pipe.bounds.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: resident.buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: domain.as_entire_binding(),
                },
            ],
        });
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("linked setup"),
            });
        {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("linked bounds"),
                timestamp_writes: None,
            });
            p.set_pipeline(&pipe.bounds);
            p.set_bind_group(0, &bg, &[]);
            p.dispatch_workgroups(count, 1, 1);
        }
        if count > 1 {
            let b = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("linked bounds merge"),
                layout: &pipe.merge.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 1,
                    resource: domain.as_entire_binding(),
                }],
            });
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("linked merge"),
                timestamp_writes: None,
            });
            p.set_pipeline(&pipe.merge);
            p.set_bind_group(0, &b, &[]);
            p.dispatch_workgroups(1, 1, 1);
        }
        let links_layout = viz_lang_compiler::link_layout(w as f32, h as f32)?;
        let mut palette = [[0.0; 4]; 8];
        for (i, c) in [
            "202D85", "A6E6DB", "D99E73", "DE4500", "161E4A", "D5DBD8", "F7F6F1", "4D5870",
        ]
        .iter()
        .enumerate()
        {
            for j in 0..3 {
                palette[i][j] =
                    u8::from_str_radix(&c[j * 2..j * 2 + 2], 16).unwrap() as f32 / 255.0;
            }
            palette[i][3] = 1.0;
        }
        let main = links_layout.main;
        let projection = links_layout.projection;
        let bars = links_layout.histogram;
        let data = Settings {
            viewport: [w as f32, h as f32, 1.0, 0.0],
            rotation: [
                angles[0].cos(),
                angles[0].sin(),
                angles[1].cos(),
                angles[1].sin(),
            ],
            palette,
            axes: links.uniforms(),
            brush: [0.0, 0.0, 1.0, 1.0],
            slice: [0.0, 1.0, 1.0, 1.0],
            main,
            plane: projection,
            bars,
        };
        let uniform = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("linked settings"),
                contents: bytemuck::bytes_of(&data),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let counters = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("linked counters"),
            size: (links.words() * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("linked views shader"),
                source: wgpu::ShaderSource::Wgsl(viz_lang_compiler::LINKED_WGSL.into()),
            });
        let compute = self
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("linked histogram compute"),
                layout: None,
                module: &module,
                entry_point: Some("histogram"),
                compilation_options: Default::default(),
                cache: None,
            });
        let cgroup = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("linked histogram bindings"),
            layout: &compute.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: resident.buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: domain.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: counters.as_entire_binding(),
                },
            ],
        });
        let pipeline = |entry, topology, blend| {
            self.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(entry),
                    layout: None,
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("pigment"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology,
                        ..Default::default()
                    },
                    depth_stencil: None,
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache: None,
                })
        };
        let particle_pipeline = pipeline(
            "particles",
            wgpu::PrimitiveTopology::PointList,
            Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::REPLACE,
            }),
        );
        let bars_pipeline = pipeline("bars", wgpu::PrimitiveTopology::TriangleList, None);
        // Render bindings expose the totals read-only. Histogram writes complete before render.
        let layout = particle_pipeline.get_bind_group_layout(0);
        let draw = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("linked particle bindings"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: resident.buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: domain.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        let bars_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("linked bar bindings"),
            layout: &bars_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: counters.as_entire_binding(),
                },
            ],
        });
        let color = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("linked canvas"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = color.create_view(&Default::default());
        let mut render = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("linked histogram"),
            timestamp_writes: None,
        });
        render.set_pipeline(&compute);
        render.set_bind_group(0, &cgroup, &[]);
        render.dispatch_workgroups(resident.rows.div_ceil(128).clamp(1, 256) as u32, 1, 1);
        drop(render);
        {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("linked draw"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.008,
                            g: 0.018,
                            b: 0.045,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            p.set_pipeline(&particle_pipeline);
            p.set_bind_group(0, &draw, &[]);
            p.draw(0..resident.rows as u32, 0..2);
            p.set_pipeline(&bars_pipeline);
            p.set_bind_group(0, &bars_bg, &[]);
            p.draw(0..6 * links.bins, 0..2);
        }
        self.queue.submit(Some(enc.finish()));
        Ok(LinkedSurface {
            color,
            width: w,
            height: h,
            view,
            uniform,
            counters,
            groups: draw,
            bars_groups: bars_bg,
            compute_groups: cgroup,
            compute,
            particles: particle_pipeline,
            bars: bars_pipeline,
            vertices: resident.rows as u32,
        })
    }
    /// Update the normalized projection brush and recompute selected counts on the GPU.
    pub fn set_linked_brush(&self, surface: &LinkedSurface, brush: [f32; 4]) -> VizResult<()> {
        if brush.iter().any(|v| !v.is_finite())
            || brush[0] > brush[2]
            || brush[1] > brush[3]
            || brush[0] < 0.0
            || brush[1] < 0.0
            || brush[2] > 1.0
            || brush[3] > 1.0
        {
            return Err(error("invalid normalized linked brush"));
        }
        self.queue
            .write_buffer(&surface.uniform, 176, bytemuck::cast_slice(&brush));
        let zeros = vec![0u32; (surface.counters.size() / 4) as usize];
        self.queue
            .write_buffer(&surface.counters, 0, bytemuck::cast_slice(&zeros));
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("linked brush update"),
            });
        {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("linked selection histogram"),
                timestamp_writes: None,
            });
            p.set_pipeline(&surface.compute);
            p.set_bind_group(0, &surface.compute_groups, &[]);
            p.dispatch_workgroups(surface.vertices.div_ceil(128).clamp(1, 256), 1, 1);
        }
        {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("linked redraw"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &surface.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.008,
                            g: 0.018,
                            b: 0.045,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            p.set_pipeline(&surface.particles);
            p.set_bind_group(0, &surface.groups, &[]);
            p.draw(0..surface.vertices, 0..2);
            p.set_pipeline(&surface.bars);
            p.set_bind_group(0, &surface.bars_groups, &[]);
            p.draw(0..(surface.counters.size() as u32 / 4 - 4) / 2 * 6, 0..2);
        }
        self.queue.submit(Some(enc.finish()));
        Ok(())
    }
    /// Explicit native readback of the linked histogram header: total and selected rows.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn linked_stats(&self, surface: &LinkedSurface) -> VizResult<[u32; 2]> {
        let resident = Resident {
            buffer: surface.counters.clone(),
            rows: surface.counters.size() as usize / 16,
            marks: 1,
            precision: viz_lang_compiler::Precision::F32,
            byte_len: surface.counters.size(),
        };
        let rows = self.read(&resident)?;
        Ok([rows[0][0], rows[0][1]])
    }
    /// Explicit native pixel readback, with WebGPU row padding removed.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_linked_rgba(&self, surface: &LinkedSurface) -> VizResult<Vec<u8>> {
        use std::sync::mpsc;
        let row = surface.width as u64 * 4;
        let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64;
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("linked pixels"),
            size: padded * surface.height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("linked pixel copy"),
            });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &surface.color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded as u32),
                    rows_per_image: Some(surface.height),
                },
            },
            wgpu::Extent3d {
                width: surface.width,
                height: surface.height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(enc.finish()));
        let slice = staging.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .map_err(|e| error(format!("GPU poll failed: {e}")))?;
        rx.recv()
            .map_err(|e| error(format!("GPU map callback failed: {e}")))?
            .map_err(|e| error(format!("GPU map failed: {e}")))?;
        let mapped = slice.get_mapped_range();
        let mut out = Vec::with_capacity((row * surface.height as u64) as usize);
        for y in 0..surface.height as usize {
            let start = y * padded as usize;
            out.extend_from_slice(&mapped[start..start + row as usize]);
        }
        Ok(out)
    }
}
