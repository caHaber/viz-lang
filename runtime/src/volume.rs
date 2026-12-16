//! Retained scalar grids and offscreen ray marching for checked volume plans.
use crate::{DeviceOwner, Runtime, error};
use std::sync::Arc;
use viz_lang_compiler::{
    VOLUME_WGSL, VizResult, VolumeColumnSource, VolumeGrid, VolumePlan, VolumeStyle, VolumeView,
};

mod column;
mod surface;
pub use column::*;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod surface_tests;

/// The sampled f32 texture, both renderers and color target share one device.
pub struct ResidentVolume {
    owner: Arc<DeviceOwner>,
    plan: VolumePlan,
    column_source: VolumeColumnSource,
    samples: wgpu::Texture,
    color: wgpu::Texture,
    target: wgpu::TextureView,
    settings: wgpu::Buffer,
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    render_submissions: u64,
    supports_indirect: bool,
    mesh: Option<surface::Mesh>,
    surface_extractions: u64,
    surface_draws: u64,
}

impl Runtime {
    /// Upload the checked samples once and submit the upload to the device queue.
    pub fn start_volume(&self, grid: &VolumeGrid, size: [u32; 2]) -> VizResult<ResidentVolume> {
        let plan = grid.plan(size)?;
        let device = self.device_handle();
        let limits = device.limits();
        if plan
            .dimensions
            .into_iter()
            .any(|n| n > limits.max_texture_dimension_3d)
            || size
                .into_iter()
                .any(|n| n > limits.max_texture_dimension_2d)
            || plan.uniform_bytes > limits.max_uniform_buffer_binding_size
            || plan.uniform_bytes > limits.max_buffer_size
            || limits.max_sampled_textures_per_shader_stage == 0
            || limits.max_uniform_buffers_per_shader_stage == 0
        {
            return Err(
                error("volume exceeds device texture or uniform limits").details(
                    serde_json::json!({
                        "dimensions":plan.dimensions, "size":size,
                        "max_3d_dimension":limits.max_texture_dimension_3d,
                        "max_2d_dimension":limits.max_texture_dimension_2d,
                        "max_uniform_binding_bytes":limits.max_uniform_buffer_binding_size,
                    }),
                ),
            );
        }
        let [nx, ny, nz] = plan.dimensions;
        let [width, height] = size;
        let samples_size = wgpu::Extent3d {
            width: nx,
            height: ny,
            depth_or_array_layers: nz,
        };
        let samples = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("volume f32 samples"),
            size: samples_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_format = wgpu::TextureFormat::Rgba8Unorm;
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("volume color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: color_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let settings = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("volume view settings"),
            size: plan.uniform_bytes,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("checked volume bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(plan.uniform_bytes),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("checked volume layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("checked scalar volume"),
            source: wgpu::ShaderSource::Wgsl(VOLUME_WGSL.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("volume ray march"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("volume_vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("volume_fragment"),
                targets: &[Some(color_format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("resident volume"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: settings.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &samples.create_view(&Default::default()),
                    ),
                },
            ],
        });
        let queue = self.queue_handle();
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &samples,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(grid.values()),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(nx * 4),
                rows_per_image: Some(ny),
            },
            samples_size,
        );
        queue.submit([]);
        let target = color.create_view(&Default::default());
        Ok(ResidentVolume {
            owner: self.owner.clone(),
            plan,
            column_source: grid.column_source(),
            samples,
            color,
            target,
            settings,
            pipeline,
            group,
            render_submissions: 0,
            supports_indirect: self.supports_indirect,
            mesh: None,
            surface_extractions: 0,
            surface_draws: 0,
        })
    }

    /// Explicitly copy and map one original f32 texel at the requested grid index.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn volume_voxel(&self, volume: &ResidentVolume, [x, y, z]: [u32; 3]) -> VizResult<f32> {
        self.validate_volume_owner(volume)?;
        let [nx, ny, nz] = volume.plan.dimensions;
        if x >= nx || y >= ny || z >= nz {
            return Err(error("voxel index is outside the volume dimensions"));
        }
        use std::sync::mpsc;
        let device = self.device_handle();
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("explicit volume voxel"),
            size: 4,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("copy one f32 voxel"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &volume.samples,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &read,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: None,
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        self.queue_handle().submit(Some(encoder.finish()));
        let slice = read.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.wait()?;
        rx.recv()
            .map_err(|e| error(format!("voxel readback callback failed: {e}")))?
            .map_err(|e| error(format!("voxel readback map failed: {e}")))?;
        let bytes = slice.get_mapped_range();
        Ok(f32::from_le_bytes(
            bytes[..4].try_into().expect("one f32 texel"),
        ))
    }

    /// Explicitly export the most recently submitted frame as tightly packed RGBA.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_volume_rgba(&self, volume: &ResidentVolume) -> VizResult<Vec<u8>> {
        self.validate_volume_owner(volume)?;
        if volume.render_submissions == 0 {
            return Err(error("draw the volume before exporting a frame"));
        }
        self.read_texture_rgba(&volume.color)
    }

    /// Explicitly read one indirect vertex-count word from the latest surface.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_volume_surface(&self, volume: &ResidentVolume) -> VizResult<u32> {
        self.validate_volume_owner(volume)?;
        let recipe = volume.plan.surface.as_ref().ok_or_else(|| {
            surface::error("draw a volume surface before inspecting its quad count")
        })?;
        let mesh = volume
            .mesh
            .as_ref()
            .ok_or_else(|| surface::error("no resident volume surface"))?;
        let vertices = self.read_words(&mesh.args, 1, |words| words[0])?;
        if !vertices.is_multiple_of(6) || u64::from(vertices / 6) > recipe.edge_bytes / 4 {
            return Err(surface::error(
                "invalid indirect volume surface vertex count",
            ));
        }
        Ok(vertices / 6)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn validate_volume_owner(&self, volume: &ResidentVolume) -> VizResult<()> {
        if !Arc::ptr_eq(&self.owner, &volume.owner) {
            return Err(error("volume belongs to a different runtime device"));
        }
        Ok(())
    }
}

impl ResidentVolume {
    pub fn plan(&self) -> &VolumePlan {
        &self.plan
    }

    /// Count render submissions and their logical uniform payload.
    pub fn render_submissions(&self) -> u64 {
        self.render_submissions
    }

    pub fn view_upload_bytes(&self) -> u64 {
        self.render_submissions * self.plan.uniform_bytes
    }

    /// Count submissions that extracted a new set of surface vertices.
    pub fn surface_extractions(&self) -> u64 {
        self.surface_extractions
    }

    /// Count surface frames submitted on this resident volume.
    pub fn surface_draws(&self) -> u64 {
        self.surface_draws
    }

    /// Extra logical mesh and depth bytes retained for reuse across styles.
    pub fn surface_bytes(&self) -> u64 {
        self.mesh.as_ref().map_or(0, |mesh| mesh.bytes)
    }

    /// Draw the selected style, using retained geometry at an unchanged level.
    pub fn draw_style(&mut self, view: &VolumeView, style: VolumeStyle) -> VizResult<()> {
        match style {
            VolumeStyle::RayMarch => self.draw(view),
            VolumeStyle::Surface => self.draw_surface(view),
        }
    }

    fn draw_surface(&mut self, view: &VolumeView) -> VizResult<()> {
        let next = self
            .plan
            .surface
            .is_none()
            .then(|| self.plan.for_style(VolumeStyle::Surface))
            .transpose()?;
        let plan = next.as_ref().unwrap_or(&self.plan);
        let uniform = plan.uniforms(view)?;
        let recipe = plan
            .surface
            .as_ref()
            .ok_or_else(|| surface::error("surface plan has no extraction recipe"))?;
        if self.mesh.is_none() {
            self.mesh = Some(surface::Mesh::new(self, plan, recipe)?);
        }
        let mesh = self.mesh.as_mut().expect("surface allocated");
        let level = view.threshold.to_bits();
        let extract = mesh.level != Some(level);
        let mut encoder =
            self.owner
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("volume surface frame"),
                });
        self.owner
            .queue
            .write_buffer(&self.settings, 0, bytemuck::bytes_of(&uniform));
        mesh.encode(
            &mut encoder,
            &self.target,
            extract.then_some(recipe.dispatch),
        );
        self.owner.queue.submit(Some(encoder.finish()));
        if extract {
            mesh.level = Some(level);
            self.surface_extractions += 1;
        }
        self.surface_draws += 1;
        self.render_submissions += 1;
        if let Some(plan) = next {
            self.plan = plan;
        }
        Ok(())
    }

    /// Update view uniforms and submit a ray-marched frame on the owning queue.
    pub fn draw(&mut self, view: &VolumeView) -> VizResult<()> {
        let next = self
            .plan
            .surface
            .is_some()
            .then(|| self.plan.for_style(VolumeStyle::RayMarch))
            .transpose()?;
        let uniform = next.as_ref().unwrap_or(&self.plan).uniforms(view)?;
        let mut encoder =
            self.owner
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("volume frame"),
                });
        self.owner
            .queue
            .write_buffer(&self.settings, 0, bytemuck::bytes_of(&uniform));
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ray march retained scalar volume"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.owner.queue.submit(Some(encoder.finish()));
        self.render_submissions += 1;
        if let Some(plan) = next {
            self.plan = plan;
        }
        Ok(())
    }
}
