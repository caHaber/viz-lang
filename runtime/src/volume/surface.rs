//! Optional extraction and draw pipelines for one resident scalar grid.
use super::ResidentVolume;
use viz_lang_compiler::{Diagnostic, VizResult, VolumePlan, VolumeSurface, volume_surface_shader};
use wgpu::*;

const DEPTH: TextureFormat = TextureFormat::Depth24Plus;

pub(super) struct Mesh {
    #[cfg(test)]
    pub(super) points: Buffer,
    #[cfg(test)]
    pub(super) edges: Buffer,
    pub(super) args: Buffer,
    pub(super) level: Option<u32>,
    pub(super) bytes: u64,
    depth: TextureView,
    extract: ComputePipeline,
    extraction_bindings: BindGroup,
    background: RenderPipeline,
    draw: RenderPipeline,
    draw_bindings: BindGroup,
}

pub(super) fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_VOLUME_SURFACE", message)
}

impl Mesh {
    pub(super) fn new(
        volume: &ResidentVolume,
        plan: &VolumePlan,
        recipe: &VolumeSurface,
    ) -> VizResult<Self> {
        let device = &volume.owner.device;
        let limits = device.limits();
        if !volume.supports_indirect
            || ![recipe.point_bytes, recipe.edge_bytes, recipe.indirect_bytes]
                .into_iter()
                .all(|bytes| {
                    bytes != 0
                        && bytes <= limits.max_storage_buffer_binding_size
                        && bytes <= limits.max_buffer_size
                })
            || limits.max_storage_buffers_per_shader_stage < 3
            || limits.max_uniform_buffers_per_shader_stage < 1
            || limits.max_sampled_textures_per_shader_stage < 1
            || limits.max_bindings_per_bind_group < 7
            || limits.max_compute_workgroup_size_x < 4
            || limits.max_compute_workgroup_size_y < 4
            || limits.max_compute_workgroup_size_z < 4
            || limits.max_compute_invocations_per_workgroup < 64
            || recipe
                .dispatch
                .into_iter()
                .any(|groups| groups == 0 || groups > limits.max_compute_workgroups_per_dimension)
        {
            return Err(error("volume surface exceeds device storage or execution limits").details(serde_json::json!({
                "dimensions":plan.dimensions, "point_bytes":recipe.point_bytes, "edge_bytes":recipe.edge_bytes,
                "storage_limit":limits.max_storage_buffer_binding_size, "dispatch":recipe.dispatch,
                "indirect":volume.supports_indirect
            })));
        }
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("checked volume surface nets"),
            source: ShaderSource::Wgsl(volume_surface_shader()?.into()),
        });
        let storage = BufferUsages::STORAGE | BufferUsages::COPY_SRC;
        let buffer = |label, size, usage| {
            device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let points = buffer("volume surface dual vertices", recipe.point_bytes, storage);
        let edges = buffer("volume surface crossing edges", recipe.edge_bytes, storage);
        let args = buffer(
            "volume surface indirect arguments",
            recipe.indirect_bytes,
            storage | BufferUsages::INDIRECT | BufferUsages::COPY_DST,
        );

        let compute_visibility = ShaderStages::COMPUTE;
        let compute_group = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("volume extraction bindings"),
            entries: &[
                buffer_entry(
                    0,
                    compute_visibility,
                    BufferBindingType::Uniform,
                    plan.uniform_bytes,
                ),
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: compute_visibility,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: false },
                        view_dimension: TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                buffer_entry(
                    2,
                    compute_visibility,
                    BufferBindingType::Storage { read_only: false },
                    32,
                ),
                buffer_entry(
                    3,
                    compute_visibility,
                    BufferBindingType::Storage { read_only: false },
                    4,
                ),
                buffer_entry(
                    4,
                    compute_visibility,
                    BufferBindingType::Storage { read_only: false },
                    recipe.indirect_bytes,
                ),
            ],
        });
        let settings = BindGroupEntry {
            binding: 0,
            resource: volume.settings.as_entire_binding(),
        };
        let samples = volume.samples.create_view(&Default::default());
        let extraction_bindings = device.create_bind_group(&BindGroupDescriptor {
            label: Some("resident volume extraction resources"),
            layout: &compute_group,
            entries: &[
                settings.clone(),
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&samples),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: points.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: edges.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: args.as_entire_binding(),
                },
            ],
        });
        let compute_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("volume extraction pipeline layout"),
            bind_group_layouts: &[Some(&compute_group)],
            immediate_size: 0,
        });
        let extract = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("extract volume surface nets"),
            layout: Some(&compute_layout),
            module: &shader,
            entry_point: Some("extract_surface"),
            compilation_options: Default::default(),
            cache: None,
        });
        let vertex = ShaderStages::VERTEX;
        let draw_group = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("volume surface draw bindings"),
            entries: &[
                buffer_entry(
                    0,
                    vertex | ShaderStages::FRAGMENT,
                    BufferBindingType::Uniform,
                    plan.uniform_bytes,
                ),
                buffer_entry(
                    5,
                    vertex,
                    BufferBindingType::Storage { read_only: true },
                    32,
                ),
                buffer_entry(6, vertex, BufferBindingType::Storage { read_only: true }, 4),
            ],
        });
        let draw_bindings = device.create_bind_group(&BindGroupDescriptor {
            label: Some("resident volume surface draw resources"),
            layout: &draw_group,
            entries: &[
                settings,
                BindGroupEntry {
                    binding: 5,
                    resource: points.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 6,
                    resource: edges.as_entire_binding(),
                },
            ],
        });
        let draw_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("volume surface draw layout"),
            bind_group_layouts: &[Some(&draw_group)],
            immediate_size: 0,
        });
        let background_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("volume surface backdrop layout"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let background = render_pipeline(
            device,
            &shader,
            &background_layout,
            "volume_vertex",
            "surface_background",
            false,
        );
        let draw = render_pipeline(
            device,
            &shader,
            &draw_layout,
            "surface_vertex",
            "surface_fragment",
            true,
        );
        let [width, height] = plan.size;
        let depth = device
            .create_texture(&TextureDescriptor {
                label: Some("volume surface depth"),
                size: Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: DEPTH,
                usage: TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());

        Ok(Self {
            #[cfg(test)]
            points,
            #[cfg(test)]
            edges,
            args,
            level: None,
            depth,
            extract,
            extraction_bindings,
            background,
            draw,
            draw_bindings,
            bytes: recipe.point_bytes
                + recipe.edge_bytes
                + recipe.indirect_bytes
                + recipe.depth_bytes,
        })
    }

    pub(super) fn encode(
        &self,
        encoder: &mut CommandEncoder,
        target: &TextureView,
        dispatch: Option<[u32; 3]>,
    ) {
        if let Some([x, y, z]) = dispatch {
            encoder.clear_buffer(&self.args, 0, None);
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some("extract retained volume surface"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.extract);
            pass.set_bind_group(0, &self.extraction_bindings, &[]);
            pass.dispatch_workgroups(x, y, z);
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("draw retained volume surface"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(1.0),
                    store: StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.background);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&self.draw);
        pass.set_bind_group(0, &self.draw_bindings, &[]);
        pass.draw_indirect(&self.args, 0);
    }
}

fn buffer_entry(
    binding: u32,
    visibility: ShaderStages,
    ty: BufferBindingType,
    min_size: u64,
) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: BufferSize::new(min_size),
        },
        count: None,
    }
}

fn render_pipeline(
    device: &Device,
    shader: &ShaderModule,
    layout: &PipelineLayout,
    vertex: &str,
    fragment: &str,
    geometry: bool,
) -> RenderPipeline {
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(fragment),
        layout: Some(layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some(vertex),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some(fragment),
            targets: &[Some(TextureFormat::Rgba8Unorm.into())],
            compilation_options: Default::default(),
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: Some(DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(geometry),
            depth_compare: Some(if geometry {
                CompareFunction::Less
            } else {
                CompareFunction::Always
            }),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}
