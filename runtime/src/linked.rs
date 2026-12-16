//! Native resident linked scatter, projection, and histogram rendering.
use crate::source_grid::{GridInput, SourceGrid};
use crate::{ColorTarget, DeviceOwner, Resident, Runtime, error};
use std::{
    ops::Deref,
    sync::{Arc, Mutex},
};
use viz_lang_compiler::{
    DevicePlan, LinkedDensityRecipe, LinkedDistribution, LinkedEqualTailRecipe,
    LinkedHistogramRecipe, LinkedMarkRecipe, LinkedProgram, LinkedSourceGridRecipe,
    LinkedViewOptions, Precision, VizResult,
};
#[cfg(not(target_arch = "wasm32"))]
use viz_lang_compiler::{LinkedEqualTail, LinkedRankBins};
use wgpu::util::DeviceExt;

mod consumer;
mod density;
use consumer::{Consumer, Producer};
pub use consumer::{
    HistogramChartActivity, HistogramChartInspection, HistogramChartPlan, HistogramChartRevision,
    LinkedChartReplacement, LinkedChartResources, LinkedChartSlot,
};
use density::Density;
pub use density::{LinkedDensityActivity, LinkedDensityCell};

pub struct LinkedSurface {
    target: ColorTarget,
    pub width: u32,
    pub height: u32,
    /// True if this device already had the same compiled link expressions.
    pub pipeline_reused: bool,
    linked_marks: LinkedMarkRecipe,
    owner: Arc<DeviceOwner>,
    frame: Mutex<HistogramChartRevision>,
    consumer_source: Option<Producer>,
    consumers: [Option<Consumer>; 2],
    view: wgpu::TextureView,
    uniform: wgpu::Buffer,
    counters: wgpu::Buffer,
    groups: wgpu::BindGroup,
    bars_groups: wgpu::BindGroup,
    compute_groups: wgpu::BindGroup,
    compute: wgpu::ComputePipeline,
    brush_groups: wgpu::BindGroup,
    brush: wgpu::ComputePipeline,
    histogram: LinkedHistogramRecipe,
    particles: wgpu::RenderPipeline,
    bars: wgpu::RenderPipeline,
    vertices: u32,
    indirect: Option<wgpu::Buffer>,
    cumulative: Option<Cumulative>,
    equal_tail: Option<EqualTail>,
    source_grid: Option<SourceGrid>,
    density: Option<Density>,
}

#[derive(Clone, Copy)]
pub(crate) enum LinkedRefresh {
    Full,
    Brush,
    Draw,
}
struct Cumulative {
    counters: wgpu::Buffer,
    pipeline: wgpu::ComputePipeline,
    bindings: wgpu::BindGroup,
}
struct EqualTail {
    recipe: LinkedEqualTailRecipe,
    summary: wgpu::Buffer,
    reduce: wgpu::ComputePipeline,
    reduce_group: wgpu::BindGroup,
    markers: wgpu::RenderPipeline,
    marker_group: wgpu::BindGroup,
}
impl Deref for LinkedSurface {
    type Target = ColorTarget;

    fn deref(&self) -> &Self::Target {
        &self.target
    }
}
impl LinkedSurface {
    pub fn linked_marks(&self) -> LinkedMarkRecipe {
        self.linked_marks
    }

    pub fn distribution(&self) -> LinkedDistribution {
        if self.cumulative.is_some() {
            LinkedDistribution::Cumulative
        } else {
            LinkedDistribution::Histogram
        }
    }

    pub fn cumulative_bytes(&self) -> u64 {
        self.cumulative
            .as_ref()
            .map_or(0, |state| state.counters.size())
    }

    pub fn equal_tail_recipe(&self) -> Option<&LinkedEqualTailRecipe> {
        self.equal_tail.as_ref().map(|state| &state.recipe)
    }

    pub fn source_grid_recipe(&self) -> Option<&LinkedSourceGridRecipe> {
        self.source_grid.as_ref().map(|grid| &grid.recipe)
    }

    /// One RGBA8 texel per projected input row, in row-major order from the top left.
    /// Attach a device consumer before submitting another selection or brush update.
    pub fn source_grid_texture(&self) -> Option<&wgpu::Texture> {
        self.source_grid.as_ref().map(|grid| &grid.color)
    }

    pub fn histogram_recipe(&self) -> &LinkedHistogramRecipe {
        &self.histogram
    }

    pub fn density_recipe(&self) -> Option<&LinkedDensityRecipe> {
        self.density.as_ref().map(|state| &state.recipe)
    }

    pub fn density_activity(&self) -> Option<LinkedDensityActivity> {
        let _frame = self.frame.lock().ok()?;
        self.density.as_ref().map(Density::activity)
    }
}
#[repr(C)]
struct LinkedIndirectArguments {
    dispatch: [u32; 3],
    draw: [u32; 4],
}

pub(crate) const INDIRECT_DRAW_OFFSET: u64 =
    std::mem::offset_of!(LinkedIndirectArguments, draw) as u64;
pub(crate) const LINKED_ARGUMENT_BYTES: u64 = std::mem::size_of::<LinkedIndirectArguments>() as u64;
const _: () =
    assert!(INDIRECT_DRAW_OFFSET == LinkedProgram::LINKED_COMPACTION_DRAW_ARGUMENT_OFFSET);
const _: () = assert!(LINKED_ARGUMENT_BYTES == LinkedProgram::LINKED_COMPACTION_ARGUMENT_BYTES);
pub(crate) const LINKED_SETTINGS_BYTES: u64 = std::mem::size_of::<Settings>() as u64;

pub(crate) struct CountedLinked<'a> {
    pub count: &'a wgpu::Buffer,
    pub arguments: &'a wgpu::Buffer,
    pub source_grid: Option<GridInput<'a>>,
}

pub(crate) struct LinkedInput<'a> {
    pub rows: &'a wgpu::Buffer,
    pub domain: &'a wgpu::Buffer,
    pub counted: Option<CountedLinked<'a>>,
    pub projection_density: bool,
    pub checked_plan: Option<&'a Arc<DevicePlan>>,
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
// Only the last program is retained. Each surface also owns its handles, so
// editing one chart cannot invalidate bindings held by a different caller.
#[derive(Clone)]
pub(crate) struct Pipelines {
    program: LinkedProgram,
    counted: bool,
    linked_marks: LinkedMarkRecipe,
    compute: wgpu::ComputePipeline,
    brush: wgpu::ComputePipeline,
    particles: wgpu::RenderPipeline,
    bars: wgpu::RenderPipeline,
    cumulative: Option<wgpu::ComputePipeline>,
    equal_tail: Option<(wgpu::ComputePipeline, wgpu::RenderPipeline)>,
    source_grid: Option<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
}

impl Runtime {
    fn linked_pipelines(
        &self,
        program: &LinkedProgram,
        counted: bool,
        source_grid: bool,
        linked_marks: LinkedMarkRecipe,
        options: LinkedViewOptions,
    ) -> VizResult<(Pipelines, bool)> {
        let mut cached = self
            .linked_pipelines
            .lock()
            .map_err(|_| error("linked pipeline cache unavailable"))?;
        if let Some(entry) = cached.as_ref().filter(|entry| {
            &entry.program == program
                && entry.counted == counted
                && entry.linked_marks == linked_marks
                && (options.distribution == LinkedDistribution::Histogram
                    || entry.cumulative.is_some())
                && (!options.equal_tail || entry.equal_tail.is_some())
                && (!source_grid || entry.source_grid.is_some())
        }) {
            return Ok((entry.clone(), true));
        }
        let wgsl = if counted {
            program.counted_wgsl()
        } else {
            program.wgsl()
        };
        let module = self
            .device_handle()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("linked views shader"),
                source: wgpu::ShaderSource::Wgsl(wgsl.into()),
            });
        let compute = |entry| {
            self.device_handle()
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(entry),
                    layout: None,
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                })
        };
        let pipeline = |entry, fragment, topology, blend| {
            self.device_handle()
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
                        entry_point: Some(fragment),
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
        let point_topology = if linked_marks.vertices_per_instance.is_some() {
            wgpu::PrimitiveTopology::TriangleList
        } else {
            wgpu::PrimitiveTopology::PointList
        };
        let particle_pipeline = pipeline(
            linked_marks.vertex_entry,
            linked_marks.fragment_entry,
            point_topology,
            Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::REPLACE,
            }),
        );
        let bars_pipeline = pipeline(
            "bars",
            "pigment",
            wgpu::PrimitiveTopology::TriangleList,
            None,
        );
        let built = Pipelines {
            program: program.clone(),
            counted,
            linked_marks,
            compute: compute(LinkedProgram::HISTOGRAM_FULL),
            brush: compute(LinkedProgram::HISTOGRAM_BRUSH),
            particles: particle_pipeline,
            bars: bars_pipeline,
            source_grid: source_grid.then(|| {
                (
                    pipeline(
                        LinkedProgram::SOURCE_GRID_VERTEX,
                        LinkedProgram::SOURCE_GRID_FRAGMENT,
                        wgpu::PrimitiveTopology::TriangleList,
                        None,
                    ),
                    pipeline(
                        LinkedProgram::SOURCE_FOCUS_VERTEX,
                        LinkedProgram::SOURCE_FOCUS_FRAGMENT,
                        wgpu::PrimitiveTopology::TriangleList,
                        None,
                    ),
                )
            }),
            cumulative: (options.distribution == LinkedDistribution::Cumulative)
                .then(|| compute(LinkedProgram::CUMULATIVE.entry)),
            equal_tail: options.equal_tail.then(|| {
                (
                    compute(LinkedProgram::EQUAL_TAIL_PASS.entry),
                    pipeline(
                        LinkedProgram::EQUAL_TAIL_MARKERS,
                        "pigment",
                        wgpu::PrimitiveTopology::TriangleList,
                        None,
                    ),
                )
            }),
        };
        *cached = Some(built.clone());
        Ok((built, false))
    }

    /// Build native linked views directly from resident GPU positions.
    pub fn render_linked_plan(
        &self,
        resident: &Resident,
        plan: &DevicePlan,
        size: [u32; 2],
        angles: [f32; 2],
    ) -> VizResult<LinkedSurface> {
        self.render_linked_plan_with_distribution(
            resident,
            plan,
            size,
            angles,
            LinkedDistribution::Histogram,
        )
    }

    /// Build native linked views with an optional cumulative distribution.
    pub fn render_linked_plan_with_distribution(
        &self,
        resident: &Resident,
        plan: &DevicePlan,
        size: [u32; 2],
        angles: [f32; 2],
        distribution: LinkedDistribution,
    ) -> VizResult<LinkedSurface> {
        self.render_linked_plan_with_options(
            resident,
            plan,
            size,
            angles,
            LinkedViewOptions {
                distribution,
                equal_tail: false,
            },
        )
    }

    /// Build native linked views with checked optional resident summaries.
    pub fn render_linked_plan_with_options(
        &self,
        resident: &Resident,
        plan: &DevicePlan,
        size: [u32; 2],
        angles: [f32; 2],
        options: LinkedViewOptions,
    ) -> VizResult<LinkedSurface> {
        self.render_linked(resident, plan, size, angles, options, false)
    }

    /// Build linked views with the exact binned projection in place of its points.
    pub fn render_linked_plan_with_density(
        &self,
        resident: &Resident,
        plan: &DevicePlan,
        size: [u32; 2],
        angles: [f32; 2],
        options: LinkedViewOptions,
    ) -> VizResult<LinkedSurface> {
        self.render_linked(resident, plan, size, angles, options, true)
    }

    fn render_linked(
        &self,
        resident: &Resident,
        plan: &DevicePlan,
        size: [u32; 2],
        angles: [f32; 2],
        options: LinkedViewOptions,
        projection_density: bool,
    ) -> VizResult<LinkedSurface> {
        self.validate_linked_plan(resident, plan, size, angles)?;
        let equal_tail = Self::linked_equal_tail(plan, options)?;
        let count = resident.rows.div_ceil(256).clamp(1, 256) as u32;
        let pipe = self.mesh_pipelines[1].get_or_init(|| {
            super::mesh::Pipelines::new(
                self.device_handle(),
                wgpu::TextureFormat::Rgba8Unorm,
                1,
                true,
                viz_lang_compiler::Precision::F32,
            )
        });
        let domain = self.device_handle().create_buffer(&wgpu::BufferDescriptor {
            label: Some("linked domain"),
            size: u64::from(count) * 32,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let bg = self
            .device_handle()
            .create_bind_group(&wgpu::BindGroupDescriptor {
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
        let mut enc =
            self.device_handle()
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
            let b = self
                .device_handle()
                .create_bind_group(&wgpu::BindGroupDescriptor {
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
        let input = LinkedInput {
            rows: &resident.buffer,
            domain: &domain,
            counted: None,
            projection_density,
            checked_plan: resident
                .checked_linked_plan
                .as_ref()
                .filter(|admitted| admitted.as_ref() == plan),
        };
        let surface = self.build_linked_surface(input, plan, size, angles, options, equal_tail)?;
        self.submit_linked_full(&surface, enc)?;
        Ok(surface)
    }

    pub(crate) fn linked_equal_tail(
        plan: &DevicePlan,
        options: LinkedViewOptions,
    ) -> VizResult<Option<LinkedEqualTailRecipe>> {
        if !options.equal_tail {
            return Ok(None);
        }
        plan.linked_program
            .as_ref()
            .and_then(LinkedProgram::equal_tail_recipe)
            .map(Some)
            .ok_or_else(|| {
                error("equal-tail bins require the canonical checked linked_bin definition")
            })
    }

    pub(crate) fn validate_linked_plan(
        &self,
        resident: &Resident,
        plan: &DevicePlan,
        [w, h]: [u32; 2],
        angles: [f32; 2],
    ) -> VizResult<()> {
        resident.backing.validate_owner(self)?;
        let links = plan
            .links
            .as_ref()
            .ok_or_else(|| error("plan has no linked views"))?;
        if !plan.resident
            || plan.linked_program.is_none()
            || !(4..=128).contains(&links.bins)
            || links.projection[0] == links.projection[1]
            || resident.rows != plan.rows
            || resident.rows == 0
            || (resident.rows as u64).checked_mul(16) != Some(resident.byte_len)
            || resident.byte_len != resident.buffer.size()
            || resident.marks != 1
            || resident.precision != Precision::F32
            || w < 128
            || h < 128
            || w.max(h) > self.device_handle().limits().max_texture_dimension_2d
            || angles.iter().any(|x| !x.is_finite())
            || resident.rows > viz_lang_compiler::webgpu::MAX_GPU_PAIRS
        {
            return Err(error("invalid linked resident plan or viewport"));
        }
        Ok(())
    }

    pub(crate) fn build_linked_surface(
        &self,
        input: LinkedInput<'_>,
        plan: &DevicePlan,
        [w, h]: [u32; 2],
        angles: [f32; 2],
        options: LinkedViewOptions,
        equal_tail_recipe: Option<LinkedEqualTailRecipe>,
    ) -> VizResult<LinkedSurface> {
        let links = plan
            .links
            .as_ref()
            .ok_or_else(|| error("plan has no linked views"))?;
        let program = plan
            .linked_program
            .as_ref()
            .ok_or_else(|| error("missing linked program"))?;
        let cumulative_bytes = options.distribution.cumulative_bytes(links.bins)?;
        let mut histogram = program.histogram_recipe(links.bins, input.counted.is_some())?;
        // The raw upload adapter exposes writable storage. A caller can
        // submit new words in the same domain before requesting a refresh.
        if input.counted.is_none() && input.rows.usage().contains(wgpu::BufferUsages::COPY_DST) {
            histogram.brush_clear = None;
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
            .device_handle()
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("linked settings"),
                contents: bytemuck::bytes_of(&data),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let counters = self.device_handle().create_buffer(&wgpu::BufferDescriptor {
            label: Some("linked counters"),
            size: (links.words() * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let linked_marks = LinkedProgram::mark_recipe(plan.rows);
        let grid = input.counted.as_ref().and_then(|group| group.source_grid);
        let (
            Pipelines {
                compute,
                brush,
                particles: particle_pipeline,
                bars: bars_pipeline,
                cumulative,
                equal_tail,
                source_grid,
                ..
            },
            pipeline_reused,
        ) = self.linked_pipelines(
            program,
            input.counted.is_some(),
            grid.is_some(),
            linked_marks,
            options,
        )?;
        let source_grid = grid
            .map(|grid| {
                SourceGrid::new(
                    self.device_handle(),
                    program.source_grid_recipe(),
                    source_grid.ok_or_else(|| error("missing source grid pipeline"))?,
                    linked_marks.vertices_per_instance.is_some(),
                    &input,
                    &uniform,
                    grid,
                )
            })
            .transpose()?;
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: input.rows.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: input.domain.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: uniform.as_entire_binding(),
            },
        ];
        if let Some(counted) = &input.counted {
            entries.push(wgpu::BindGroupEntry {
                binding: LinkedProgram::COUNT_BINDING,
                resource: counted.count.as_entire_binding(),
            });
        }
        let draw = self
            .device_handle()
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("linked particle bindings"),
                layout: &particle_pipeline.get_bind_group_layout(0),
                entries: &entries,
            });
        entries.push(wgpu::BindGroupEntry {
            binding: 3,
            resource: counters.as_entire_binding(),
        });
        let compute_group = |pipeline: &wgpu::ComputePipeline, label| {
            self.device_handle()
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &entries,
                })
        };
        let cgroup = compute_group(&compute, "linked full histogram bindings");
        let brush_groups = compute_group(&brush, "linked brush-only histogram bindings");
        let cumulative = cumulative
            .filter(|_| cumulative_bytes != 0)
            .map(|pipeline| {
                let prefix = self.device_handle().create_buffer(&wgpu::BufferDescriptor {
                    label: Some("linked cumulative counters"),
                    size: cumulative_bytes,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                });
                let resources = [&counters, &prefix];
                let entries = LinkedProgram::CUMULATIVE
                    .bindings
                    .iter()
                    .zip(resources)
                    .map(|(&(binding, _), buffer)| wgpu::BindGroupEntry {
                        binding,
                        resource: buffer.as_entire_binding(),
                    })
                    .collect::<Vec<_>>();
                let bindings = self
                    .device_handle()
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("linked cumulative bindings"),
                        layout: &pipeline.get_bind_group_layout(0),
                        entries: &entries,
                    });
                Cumulative {
                    counters: prefix,
                    pipeline,
                    bindings,
                }
            });
        let displayed_counts = cumulative
            .as_ref()
            .map_or(&counters, |state| &state.counters);
        let bars_bg = self
            .device_handle()
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("linked bar bindings"),
                layout: &bars_pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: displayed_counts.as_entire_binding(),
                    },
                ],
            });
        let equal_tail = equal_tail_recipe
            .zip(equal_tail)
            .map(|(recipe, (reduce, markers))| {
                let summary = self.device_handle().create_buffer(&wgpu::BufferDescriptor {
                    label: Some("linked equal-tail bins"),
                    size: recipe.summary_bytes,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                });
                let bind = |layout: &wgpu::BindGroupLayout,
                            bindings: &[(u32, &str)],
                            first: &wgpu::Buffer| {
                    let entries = bindings
                        .iter()
                        .zip([first, &summary])
                        .map(|(&(binding, _), buffer)| wgpu::BindGroupEntry {
                            binding,
                            resource: buffer.as_entire_binding(),
                        })
                        .collect::<Vec<_>>();
                    self.device_handle()
                        .create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("linked equal-tail bindings"),
                            layout,
                            entries: &entries,
                        })
                };
                let reduce_group = bind(
                    &reduce.get_bind_group_layout(0),
                    recipe.pass.bindings,
                    &counters,
                );
                let marker_group = bind(
                    &markers.get_bind_group_layout(0),
                    recipe.marker_bindings,
                    &uniform,
                );
                EqualTail {
                    recipe,
                    summary,
                    reduce,
                    reduce_group,
                    markers,
                    marker_group,
                }
            });
        let color = self
            .device_handle()
            .create_texture(&wgpu::TextureDescriptor {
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
        let density = if input.projection_density {
            let counted = input.counted.is_some();
            let recipe = program.density_recipe(counted).ok_or_else(|| {
                error("linked density requires the checked standard bin and selection definitions")
            })?;
            let wgsl = program
                .density_wgsl(counted)
                .ok_or_else(|| error("missing linked density shader"))?;
            Some(Density::new(
                self,
                &input,
                &uniform,
                plan.rows as u32,
                recipe,
                wgsl,
            )?)
        } else {
            None
        };
        Ok(LinkedSurface {
            owner: self.owner.clone(),
            frame: Mutex::new(HistogramChartRevision::for_producer()),
            consumer_source: input.checked_plan.map(|admitted| Producer {
                plan: admitted.clone(),
                domain: input.domain.clone(),
                counted: input.counted.is_some(),
            }),
            consumers: [None, None],
            pipeline_reused,
            linked_marks,
            target: ColorTarget { color },
            width: w,
            height: h,
            view,
            uniform,
            counters,
            groups: draw,
            bars_groups: bars_bg,
            compute_groups: cgroup,
            compute,
            brush_groups,
            brush,
            histogram,
            particles: particle_pipeline,
            bars: bars_pipeline,
            vertices: plan.rows as u32,
            indirect: input.counted.map(|counted| counted.arguments.clone()),
            source_grid,
            cumulative,
            equal_tail,
            density,
        })
    }

    fn validate_linked_owner(&self, surface: &LinkedSurface) -> VizResult<()> {
        if !Arc::ptr_eq(&self.owner, &surface.owner) {
            return Err(error(
                "linked surface belongs to a different runtime device",
            ));
        }
        Ok(())
    }
    /// Update the normalized projection brush and recompute selected counts on the GPU.
    pub fn set_linked_brush(&self, surface: &LinkedSurface, brush: [f32; 4]) -> VizResult<()> {
        self.set_linked_selection(surface, brush, [0.0, 1.0])
    }

    /// Set both closed brushes in one 24-byte update and replace the
    /// selected population. The full histogram remains resident.
    pub fn set_linked_selection(
        &self,
        surface: &LinkedSurface,
        brush: [f32; 4],
        slice: [f32; 2],
    ) -> VizResult<()> {
        self.validate_linked_owner(surface)?;
        if brush.iter().chain(&slice).any(|v| !v.is_finite())
            || slice[0] < 0.0
            || slice[1] > 1.0
            || slice[0] > slice[1]
            || brush[0] > brush[2]
            || brush[1] > brush[3]
            || brush[0] < 0.0
            || brush[1] < 0.0
            || brush[2] > 1.0
            || brush[3] > 1.0
        {
            return Err(error("invalid normalized linked brush"));
        }
        let mut frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        let values = [brush[0], brush[1], brush[2], brush[3], slice[0], slice[1]];
        self.queue_handle().write_buffer(
            &surface.uniform,
            std::mem::offset_of!(Settings, brush) as u64,
            bytemuck::cast_slice(&values),
        );
        let enc = self
            .device_handle()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("linked brush update"),
            });
        self.draw_linked(surface, enc, LinkedRefresh::Brush, &mut frame);
        Ok(())
    }

    /// Highlight a zero-based projected input ordinal on all three linked panels.
    /// A change uploads one u32 and redraws without recomputing bins or the grid.
    /// Excluded rows have no mark. The focus follows the same input across
    /// compactions until cleared with `None`. No positions or counts are read back.
    pub fn set_linked_source_focus(
        &self,
        surface: &LinkedSurface,
        ordinal: Option<usize>,
    ) -> VizResult<()> {
        self.validate_linked_owner(surface)?;
        let grid = surface
            .source_grid
            .as_ref()
            .ok_or_else(|| error("source focus requires a source grid"))?;
        let encoded = match ordinal {
            None => 0,
            Some(i) if i < surface.vertices as usize => i as u32 + 1,
            _ => return Err(error("source focus ordinal outside projection")),
        };
        let mut frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        if grid.set_focus(self.queue_handle(), encoded) {
            let enc =
                self.device_handle()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("linked source focus update"),
                    });
            self.draw_linked(surface, enc, LinkedRefresh::Draw, &mut frame);
        }
        Ok(())
    }

    /// Rotate a retained scene with a 16-byte uniform update. The projection
    /// and selection are in data coordinates, independent of this camera.
    pub fn set_linked_camera(&self, surface: &LinkedSurface, angles: [f32; 2]) -> VizResult<()> {
        self.validate_linked_owner(surface)?;
        if angles.iter().any(|a| !a.is_finite()) {
            return Err(error("invalid linked camera angle"));
        }
        let mut frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        let [yaw, pitch] = angles;
        let values = [yaw.cos(), yaw.sin(), pitch.cos(), pitch.sin()];
        self.queue_handle().write_buffer(
            &surface.uniform,
            std::mem::offset_of!(Settings, rotation) as u64,
            bytemuck::cast_slice(&values),
        );
        let enc = self
            .device_handle()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("linked camera update"),
            });
        self.draw_linked(surface, enc, LinkedRefresh::Draw, &mut frame);
        Ok(())
    }

    pub(crate) fn submit_linked_full(
        &self,
        surface: &LinkedSurface,
        enc: wgpu::CommandEncoder,
    ) -> VizResult<()> {
        let mut frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        self.draw_linked(surface, enc, LinkedRefresh::Full, &mut frame);
        Ok(())
    }

    fn draw_linked(
        &self,
        surface: &LinkedSurface,
        mut enc: wgpu::CommandEncoder,
        refresh: LinkedRefresh,
        frame: &mut HistogramChartRevision,
    ) {
        let reduction = match (refresh, surface.histogram.brush_clear) {
            (LinkedRefresh::Full, _) | (LinkedRefresh::Brush, None) => {
                enc.clear_buffer(&surface.counters, 0, None);
                Some((
                    &surface.compute,
                    &surface.compute_groups,
                    "linked full histogram",
                ))
            }
            (LinkedRefresh::Brush, Some(ranges)) => {
                for range in ranges {
                    enc.clear_buffer(&surface.counters, range.offset, Some(range.bytes));
                }
                Some((
                    &surface.brush,
                    &surface.brush_groups,
                    "linked brush-only histogram",
                ))
            }
            (LinkedRefresh::Draw, _) => None,
        };
        if let Some((pipeline, bindings, label)) = reduction {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(label),
                timestamp_writes: None,
            });
            p.set_pipeline(pipeline);
            p.set_bind_group(0, bindings, &[]);
            if let Some(arguments) = &surface.indirect {
                p.dispatch_workgroups_indirect(arguments, 0);
            } else {
                p.dispatch_workgroups(surface.vertices.div_ceil(128).clamp(1, 256), 1, 1);
            }
            drop(p);
            if let Some(cumulative) = &surface.cumulative {
                let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("linked selection cumulative distribution"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&cumulative.pipeline);
                pass.set_bind_group(0, &cumulative.bindings, &[]);
                pass.dispatch_workgroups(1, 1, 1);
            }
            if let Some(equal_tail) = &surface.equal_tail {
                let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("linked equal-tail rank bins"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&equal_tail.reduce);
                pass.set_bind_group(0, &equal_tail.reduce_group, &[]);
                pass.dispatch_workgroups(1, 1, 1);
            }
        }
        if let Some(density) = &surface.density {
            let density_refresh = match refresh {
                LinkedRefresh::Brush if surface.histogram.brush_clear.is_none() => {
                    LinkedRefresh::Full
                }
                refresh => refresh,
            };
            density.encode(&mut enc, density_refresh);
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
            if let Some(density) = &surface.density {
                density.draw_orbit(
                    &mut p,
                    surface.vertices,
                    surface.linked_marks.vertices_per_instance,
                );
                density.draw_cells(&mut p);
            } else if let Some(arguments) = &surface.indirect {
                p.draw_indirect(arguments, INDIRECT_DRAW_OFFSET);
            } else {
                let [vertices, instances] = surface.linked_marks.draw_counts(surface.vertices);
                p.draw(0..vertices, 0..instances);
            }
            p.set_pipeline(&surface.bars);
            p.set_bind_group(0, &surface.bars_groups, &[]);
            p.draw(0..(surface.counters.size() as u32 / 4 - 4) / 2 * 6, 0..2);
            if let Some(equal_tail) = &surface.equal_tail {
                p.set_pipeline(&equal_tail.markers);
                p.set_bind_group(0, &equal_tail.marker_group, &[]);
                p.draw(
                    0..equal_tail.recipe.marker_vertices,
                    0..equal_tail.recipe.marker_instances,
                );
            }
            if let Some(grid) = &surface.source_grid {
                grid.draw_focus(&mut p);
            }
        }
        if !matches!(refresh, LinkedRefresh::Draw)
            && let Some(grid) = &surface.source_grid
        {
            grid.encode(&mut enc);
        }
        let refresh_histogram = !matches!(refresh, LinkedRefresh::Draw);
        if refresh_histogram {
            for consumer in surface.consumers.iter().flatten() {
                consumer.encode(&mut enc);
            }
        }
        self.queue_handle().submit(Some(enc.finish()));
        if refresh_histogram {
            frame.histogram += 1;
            if surface.density.is_some() {
                frame.density += 1;
            }
            if matches!(refresh, LinkedRefresh::Full) {
                frame.range += 1;
            }
            for consumer in surface.consumers.iter().flatten() {
                consumer.submitted(*frame, false);
            }
        }
    }
    /// Explicit native readback of the linked histogram header: total and selected rows.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn linked_stats(&self, surface: &LinkedSurface) -> VizResult<[u32; 2]> {
        self.validate_linked_owner(surface)?;
        let _frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        self.read_words(&surface.counters, 2, |words| [words[0], words[1]])
    }

    /// Explicitly inspect all counters including odd bin counts. The first
    /// four words hold total, selected, peak and reserved, followed by the
    /// full population and selected population arrays in bin order.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn linked_histogram(&self, surface: &LinkedSurface) -> VizResult<Vec<u32>> {
        self.validate_linked_owner(surface)?;
        let _frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        self.read_words(
            &surface.counters,
            surface.counters.size() as usize / 4,
            |words| words.to_vec(),
        )
    }

    /// Explicitly inspect inclusive cumulative counts for the two populations.
    /// The four-word header contains total, selected, total (scale), and zero.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn linked_cumulative(&self, surface: &LinkedSurface) -> VizResult<Vec<u32>> {
        self.validate_linked_owner(surface)?;
        let _frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        let cumulative = surface
            .cumulative
            .as_ref()
            .ok_or_else(|| error("linked surface has no cumulative distribution"))?;
        self.read_words(
            &cumulative.counters,
            cumulative.counters.size() as usize / 4,
            |words| words.to_vec(),
        )
    }

    /// Explicit 32-byte inspection of the two inclusive rank triples.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_linked_equal_tail(&self, surface: &LinkedSurface) -> VizResult<LinkedEqualTail> {
        self.validate_linked_owner(surface)?;
        let _frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        let state = surface
            .equal_tail
            .as_ref()
            .ok_or_else(|| error("linked surface has no equal-tail bin summary"))?;
        self.read_words(
            &state.summary,
            state.recipe.summary_bytes as usize / 4,
            |words| {
                let population = |offset| {
                    let bin = |word| (word != LinkedProgram::EMPTY_RANK_BIN).then_some(word);
                    LinkedRankBins {
                        count: words[offset],
                        p10: bin(words[offset + 1]),
                        p50: bin(words[offset + 2]),
                        p90: bin(words[offset + 3]),
                    }
                };
                LinkedEqualTail {
                    all: population(0),
                    selected: population(4),
                }
            },
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn read_source_grid_rgba(&self, surface: &LinkedSurface) -> VizResult<Vec<u8>> {
        self.validate_linked_owner(surface)?;
        let _frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        self.read_texture_rgba(
            surface
                .source_grid_texture()
                .ok_or_else(|| error("source grid was not requested"))?,
        )
    }

    /// Explicit native pixel readback, with WebGPU row padding removed.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_linked_rgba(&self, surface: &LinkedSurface) -> VizResult<Vec<u8>> {
        self.validate_linked_owner(surface)?;
        let _frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        self.read_texture_rgba(&surface.color)
    }
}
