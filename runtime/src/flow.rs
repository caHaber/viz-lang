//! Retained planar trajectories over a checked pair of component kernels.
//! One command queue orders the time uniforms, integration and draw passes.
use crate::{DeviceOwner, Runtime, error};
use std::sync::Arc;
use viz_lang_compiler::{FlowField, FlowPlan, VizResult};

/// History is frame-major. The first slot starts with the uploaded seeds.
/// Each successful step moves the head, overwriting the oldest slot.
pub struct FlowSimulation {
    owner: Arc<DeviceOwner>,
    plan: FlowPlan,
    state: wgpu::Buffer,
    faults: wgpu::Buffer,
    settings: wgpu::Buffer,
    clocks: wgpu::Buffer,
    color: wgpu::Texture,
    view: wgpu::TextureView,
    compute: wgpu::ComputePipeline,
    update: wgpu::BindGroup,
    trails: wgpu::RenderPipeline,
    draw: wgpu::BindGroup,
    head: u32,
    segments: u32,
    drawn: bool,
}

impl Runtime {
    pub fn start_flow(
        &self,
        field: &FlowField,
        seeds: &[[f32; 2]],
        history: u32,
        size: [u32; 2],
    ) -> VizResult<FlowSimulation> {
        let plan = field.plan(seeds.len(), history, size)?;
        let [width, height] = size;
        let device = self.device_handle();
        let limits = device.limits();
        if width.max(height) > limits.max_texture_dimension_2d
            || plan.state_bytes > limits.max_buffer_size
            || plan.state_bytes > limits.max_storage_buffer_binding_size
            || plan.workgroups > limits.max_compute_workgroups_per_dimension
            || limits.max_uniform_buffer_binding_size < plan.clock_bytes
            || limits.max_uniform_buffers_per_shader_stage < 2
        {
            return Err(error(
                "flow dimensions exceed device texture, buffer or dispatch limits",
            ));
        }
        let mut particles = Vec::with_capacity(seeds.len());
        for (i, &[x, y]) in seeds.iter().enumerate() {
            if !(0.0..=2.0).contains(&x) || !(0.0..=1.0).contains(&y) {
                return Err(error("flow seed outside the 2 m by 1 m plane")
                    .details(serde_json::json!({"row":i})));
            }
            particles.push([x, y, 0., 1.]);
        }
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as Usage;
        let state = buffer(
            "flow history",
            plan.state_bytes,
            Usage::STORAGE | Usage::COPY_DST | Usage::COPY_SRC,
        );
        let faults = buffer(
            "flow guard count",
            plan.guard_bytes,
            Usage::STORAGE | Usage::COPY_SRC,
        );
        let settings = buffer(
            "flow time",
            plan.settings_bytes,
            Usage::UNIFORM | Usage::COPY_DST,
        );
        let clocks = buffer(
            "flow clock batch",
            plan.clock_bytes,
            Usage::UNIFORM | Usage::COPY_DST,
        );
        self.queue_handle()
            .write_buffer(&state, 0, bytemuck::cast_slice(&particles));
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("flow trails"),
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
        let view = color.create_view(&Default::default());
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("checked planar flow"),
            source: wgpu::ShaderSource::Wgsl(field.transport_wgsl().into()),
        });
        let compute = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(FlowField::ADVANCE_ENTRY),
            layout: None,
            module: &module,
            entry_point: Some(FlowField::ADVANCE_ENTRY),
            compilation_options: Default::default(),
            cache: None,
        });
        let trails = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("trajectory trails"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(FlowField::NATIVE_TRAIL_ENTRY),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(FlowField::FRAGMENT_ENTRY),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let group = |layout: &wgpu::BindGroupLayout, bindings: &[(u32, &wgpu::Buffer)]| {
            let entries = bindings
                .iter()
                .map(|(binding, b)| wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: b.as_entire_binding(),
                })
                .collect::<Vec<_>>();
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("retained flow"),
                layout,
                entries: &entries,
            })
        };
        let update = group(
            &compute.get_bind_group_layout(0),
            &[(0, &settings), (1, &state), (2, &faults), (4, &clocks)],
        );
        let draw = group(
            &trails.get_bind_group_layout(0),
            &[(0, &settings), (3, &state)],
        );
        Ok(FlowSimulation {
            owner: self.owner.clone(),
            plan,
            state,
            faults,
            settings,
            clocks,
            color,
            view,
            compute,
            update,
            trails,
            draw,
            head: 0,
            segments: 0,
            drawn: false,
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn check_flow(&self, flow: &FlowSimulation) -> VizResult<()> {
        if !Arc::ptr_eq(&self.owner, &flow.owner) {
            return Err(error("flow belongs to a different runtime"));
        }
        Ok(())
    }

    /// An explicit four-byte inspection. A failed particle remains invalid
    /// until the simulation is replaced and is counted only once.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn flow_failures(&self, flow: &FlowSimulation) -> VizResult<u32> {
        self.check_flow(flow)?;
        self.read_words(&flow.faults, 1, |words| words[0])
    }

    /// One explicit 16-byte inspection at a time, including the valid flag.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn flow_particle(
        &self,
        flow: &FlowSimulation,
        index: u32,
        age: u32,
    ) -> VizResult<[f32; 4]> {
        self.check_flow(flow)?;
        if index >= flow.plan.particles || age > flow.segments {
            return Err(error("particle or history index out of range"));
        }
        let slot = (flow.head + flow.plan.history - age) % flow.plan.history;
        let offset = u64::from(slot * flow.plan.particles + index) * 16;
        self.read_words_at(&flow.state, offset, 4, |words| {
            std::array::from_fn(|i| f32::from_bits(words[i]))
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_flow_rgba(&self, flow: &FlowSimulation) -> VizResult<Vec<u8>> {
        self.check_flow(flow)?;
        if !flow.drawn {
            return Err(error("draw current flow before exporting a frame"));
        }
        self.read_texture_rgba(&flow.color)
    }
}

impl FlowSimulation {
    pub fn plan(&self) -> &FlowPlan {
        &self.plan
    }
    pub fn state(&self) -> &wgpu::Buffer {
        &self.state
    }
    pub fn head(&self) -> u32 {
        self.head
    }

    /// Queue one midpoint step. The field accepts seconds. The caller owns
    /// the clock and can choose a new step length without reallocating.
    pub fn advance(&mut self, time_s: f32, dt_s: f32) -> VizResult<()> {
        self.advance_batch(&[[time_s, dt_s]])
    }

    /// Queue one budgeted batch of explicit f32 clocks. Empty batches do
    /// no work, and every clock is checked before the ring can change.
    pub fn advance_batch(&mut self, clocks: &[[f32; 2]]) -> VizResult<()> {
        if clocks.is_empty() {
            return Ok(());
        }
        if clocks.len() > self.plan.batch_steps as usize {
            return Err(error(
                "flow batch exceeds the portable particle-step budget",
            ));
        }
        for &[time, dt] in clocks {
            FlowField::validate_step(time, dt)?;
        }
        let steps = clocks.len() as u32;
        let frame = [
            self.plan.particles,
            self.plan.history,
            self.head,
            steps,
            0,
            0,
            0,
            0,
        ];
        self.owner
            .queue
            .write_buffer(&self.settings, 0, bytemuck::cast_slice(&frame));
        self.owner
            .queue
            .write_buffer(&self.clocks, 0, bytemuck::cast_slice(clocks));
        let mut enc = self
            .owner
            .device
            .create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("flow midpoint"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.compute);
            pass.set_bind_group(0, &self.update, &[]);
            pass.dispatch_workgroups(self.plan.workgroups, 1, 1);
        }
        self.owner.queue.submit(Some(enc.finish()));
        self.head = (self.head + steps) % self.plan.history;
        self.segments = (self.segments + steps).min(self.plan.history - 1);
        self.drawn = false;
        Ok(())
    }

    /// Draw the current ring of trajectory segments with no coordinate copy.
    pub fn draw(&mut self) -> VizResult<()> {
        if self.segments == 0 {
            return Err(error("advance the field before drawing trails"));
        }
        let mut enc = self
            .owner
            .device
            .create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("flow trails"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.026,
                            g: 0.068,
                            b: 0.147,
                            a: 1.,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.trails);
            pass.set_bind_group(0, &self.draw, &[]);
            pass.draw(0..self.plan.particles * 2, 0..self.segments);
        }
        self.owner.queue.submit(Some(enc.finish()));
        self.drawn = true;
        Ok(())
    }
}
