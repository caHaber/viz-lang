//! A second device-owned view reading one column of the admitted R32Float texture.
use super::ResidentVolume;
use crate::{DeviceOwner, Runtime, error};
use std::sync::Arc;
use viz_lang_compiler::{VizResult, VolumeColumnPlan, VolumeColumnRequest, VolumeColumnSelection};
use wgpu::util::DeviceExt;

#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct VolumeColumnActivity {
    pub axis_upload_bytes: u64,
    pub settings_upload_bytes: u64,
    pub selector_upload_bytes: u64,
    pub passes: u64,
    pub draws: u64,
    pub submissions: u64,
    pub cursor_updates: u64,
    pub inspection_bytes: u64,
    pub automatic_readback_bytes: u64,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct VolumeColumnInspection {
    pub identity: String,
    pub status: u32,
    pub start_row: u32,
    /// The original Float32 payloads. Convert with f32::from_bits.
    pub words: Vec<u32>,
    pub readback_bytes: u64,
}

pub struct ResidentVolumeColumn {
    owner: Arc<DeviceOwner>,
    plan: VolumeColumnPlan,
    size: [u32; 2],
    selector: wgpu::Buffer,
    domain: wgpu::Buffer,
    raw: wgpu::Buffer,
    sample: wgpu::ComputePipeline,
    sample_group: wgpu::BindGroup,
    draw: wgpu::RenderPipeline,
    draw_group: wgpu::BindGroup,
    color: wgpu::Texture,
    color_view: wgpu::TextureView,
    selection: Option<VolumeColumnSelection>,
    activity: VolumeColumnActivity,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Settings {
    viewport: [f32; 4],
    rotation: [f32; 4],
    palette: [[f32; 4]; 8],
    grid: [u32; 4],
}

impl Runtime {
    /// Initialize a second view of the same checked R32Float texture.
    pub fn start_volume_column(
        &self,
        volume: &ResidentVolume,
        plan: &VolumeColumnPlan,
        size: [u32; 2],
    ) -> VizResult<ResidentVolumeColumn> {
        self.validate_volume_owner(volume)?;
        if plan.source != volume.column_source {
            return Err(error(
                "volume column plan belongs to a different checked grid",
            ));
        }
        let device = self.device_handle();
        let limits = device.limits();
        let [width, height] = size;
        if width.min(height) < 128
            || width.max(height) > limits.max_texture_dimension_2d.min(4096)
            || u64::from(width) * u64::from(height) > 4_194_304
            || limits.max_compute_workgroup_size_x < 64
            || limits.max_compute_invocations_per_workgroup < 64
            || limits.max_storage_buffers_per_shader_stage < 4
            || limits.max_bindings_per_bind_group < 6
            || limits.max_uniform_buffer_binding_size < std::mem::size_of::<Settings>() as u64
            || plan.marks_bytes.max(plan.axis_bytes)
                > limits
                    .max_buffer_size
                    .min(limits.max_storage_buffer_binding_size)
        {
            return Err(error("volume column exceeds device or viewport limits"));
        }
        let storage = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let selector = storage(
            "volume column selector",
            plan.selector_bytes + plan.range_bytes,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let mut range = [0.0; 4];
        range[..2].copy_from_slice(&plan.source.range());
        self.queue_handle().write_buffer(
            &selector,
            plan.selector_bytes,
            bytemuck::cast_slice(&range),
        );
        let centres = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("checked physical volume axis positions"),
            contents: bytemuck::cast_slice(&plan.source.axis_positions()),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let marks = storage(
            "volume column projected marks",
            plan.marks_bytes,
            wgpu::BufferUsages::STORAGE,
        );
        let inspectable = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC;
        let domain = storage(
            "volume column checked domain",
            plan.domain_bytes,
            inspectable,
        );
        let raw = storage(
            "volume column original values",
            plan.values_bytes,
            inspectable,
        );
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("checked volume column extraction"),
            source: wgpu::ShaderSource::Wgsl(plan.transport_wgsl().into()),
        });
        // R32Float is sampled with textureLoad and requires no filtering feature.
        let sample_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("volume column bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                buffer_layout(1, wgpu::BufferBindingType::Uniform),
                buffer_layout(2, wgpu::BufferBindingType::Storage { read_only: true }),
                buffer_layout(3, wgpu::BufferBindingType::Storage { read_only: false }),
                buffer_layout(4, wgpu::BufferBindingType::Storage { read_only: false }),
                buffer_layout(5, wgpu::BufferBindingType::Storage { read_only: false }),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("volume column extraction layout"),
            bind_group_layouts: &[Some(&sample_layout)],
            immediate_size: 0,
        });
        let sample = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("sample checked volume column"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("sample_column"),
            compilation_options: Default::default(),
            cache: None,
        });
        let texture_view = volume.samples.create_view(&Default::default());
        let sample_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("volume column bound resources"),
            layout: &sample_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&texture_view),
                },
                column_binding(1, &selector),
                column_binding(2, &centres),
                column_binding(3, &marks),
                column_binding(4, &raw),
                column_binding(5, &domain),
            ],
        });
        let trace = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("checked physical profile trace"),
            source: wgpu::ShaderSource::Wgsl(plan.trace_wgsl().into()),
        });
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let draw = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("draw checked volume column"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &trace,
                entry_point: Some("surface"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &trace,
                entry_point: Some("pigment"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let mut palette = [[0.0; 4]; 8];
        palette[0] = [0.125, 0.176, 0.522, 1.0];
        let settings = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("volume column view settings"),
            contents: bytemuck::bytes_of(&Settings {
                viewport: [width as f32, height as f32, 1.0, 0.0],
                rotation: [1.0, 0.0, 1.0, 0.0],
                palette,
                grid: [(plan.marks_bytes / 16) as u32, 1, 0, 0],
            }),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let draw_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("draw bound volume column"),
            layout: &draw.get_bind_group_layout(0),
            entries: &[
                column_binding(0, &marks),
                column_binding(1, &domain),
                column_binding(2, &settings),
            ],
        });
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("volume column color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let color_view = color.create_view(&Default::default());
        Ok(ResidentVolumeColumn {
            owner: self.owner.clone(),
            plan: plan.clone(),
            size,
            selector,
            domain,
            raw,
            sample,
            sample_group,
            draw,
            draw_group,
            color,
            color_view,
            selection: None,
            activity: VolumeColumnActivity {
                axis_upload_bytes: centres.size(),
                settings_upload_bytes: settings.size() + plan.range_bytes,
                ..Default::default()
            },
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_volume_column(
        &self,
        column: &mut ResidentVolumeColumn,
        expected: Option<&str>,
        slot: Option<u32>,
    ) -> VizResult<VolumeColumnInspection> {
        self.validate_column_owner(column)?;
        let selected = column
            .selection
            .as_ref()
            .ok_or_else(|| error("volume column has no submitted frame"))?;
        if expected.is_some_and(|id| id != selected.id)
            || slot.is_some_and(|index| index >= selected.samples)
        {
            return Err(error(
                "volume column inspection needs the current line and a valid slot",
            ));
        }
        let (start, count) = slot.map_or((0, selected.samples), |slot| (slot, 1));
        let components = [
            (&column.domain, 28, 1),
            (&column.raw, u64::from(start) * 4, count as usize),
        ];
        let receipt = self.read_buffer_ranges(components.into_iter(), |words| {
            let status = f32::from_bits(words[0]) as u32;
            VolumeColumnInspection {
                identity: selected.id.clone(),
                status,
                start_row: start,
                words: if status == 0 {
                    words[1..].to_vec()
                } else {
                    Vec::new()
                },
                readback_bytes: words.len() as u64 * 4,
            }
        })?;
        column.activity.inspection_bytes += receipt.readback_bytes;
        Ok(receipt)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_volume_column_rgba(&self, column: &ResidentVolumeColumn) -> VizResult<Vec<u8>> {
        self.validate_column_owner(column)?;
        if column.selection.is_none() {
            return Err(error("volume column has no submitted frame"));
        }
        self.read_texture_rgba(&column.color)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn validate_column_owner(&self, column: &ResidentVolumeColumn) -> VizResult<()> {
        if !Arc::ptr_eq(&self.owner, &column.owner) {
            return Err(error("volume column belongs to a different runtime device"));
        }
        Ok(())
    }
}

fn column_binding(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn buffer_layout(binding: u32, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

impl ResidentVolumeColumn {
    pub fn plan(&self) -> &VolumeColumnPlan {
        &self.plan
    }
    pub fn activity(&self) -> VolumeColumnActivity {
        self.activity
    }
    pub fn color(&self) -> Option<&wgpu::Texture> {
        self.selection.as_ref().map(|_| &self.color)
    }
    pub fn logical_bytes(&self) -> u64 {
        let plan = &self.plan;
        plan.axis_bytes
            + plan.selector_bytes
            + plan.range_bytes
            + plan.marks_bytes
            + plan.values_bytes
            + plan.domain_bytes
            + std::mem::size_of::<Settings>() as u64
            + u64::from(self.size[0]) * u64::from(self.size[1]) * 4
    }

    /// A change only to the sample along the line updates cursor metadata.
    pub fn select(&mut self, request: &VolumeColumnRequest) -> VizResult<VolumeColumnSelection> {
        let selection = self.plan.select(request)?;
        if let Some(last) = &self.selection
            && last.id == selection.id
        {
            if last.selected_row != selection.selected_row {
                self.activity.cursor_updates += 1;
            }
            self.selection = Some(selection.clone());
            return Ok(selection);
        }
        let [x, y, z] = selection.voxel;
        self.owner.queue.write_buffer(
            &self.selector,
            0,
            bytemuck::cast_slice(&[x, y, z, selection.axis]),
        );
        let mut encoder =
            self.owner
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("volume column update"),
                });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("sample volume texture column"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.sample);
            pass.set_bind_group(0, &self.sample_group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("draw volume texture column"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.970,
                            g: 0.965,
                            b: 0.945,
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
            pass.set_pipeline(&self.draw);
            pass.set_bind_group(0, &self.draw_group, &[]);
            pass.draw(0..(selection.samples - 1) * 6, 0..1);
        }
        self.owner.queue.submit(Some(encoder.finish()));
        self.activity.selector_upload_bytes += self.plan.selector_bytes;
        self.activity.passes += 1;
        self.activity.draws += 1;
        self.activity.submissions += 1;
        self.selection = Some(selection.clone());
        Ok(selection)
    }
}
