//! Connect a checked linked projection to stable compaction and indirect draws.
use crate::{
    Compaction, CompactionPlan, DeviceOwner, HistogramChartPlan, HistogramChartRevision,
    LinkedChartReplacement, LinkedChartSlot, LinkedSurface, ResidentProjection, Runtime,
    SelectionBox,
    compact::Pass,
    error,
    linked::{CountedLinked, LINKED_ARGUMENT_BYTES, LINKED_SETTINGS_BYTES, LinkedInput},
    source_grid::{GridInput, LinkedSourceGridPlan},
};
use std::sync::Arc;
use viz_lang_compiler::{
    Axis, CompactionShape, DensityLine, HistogramChart, LinkedDistribution, LinkedHistogramRecipe,
    LinkedMarkRecipe, LinkedProgram, LinkedViewOptions, VizResult,
};

const DOMAIN_BYTES: u64 = LinkedProgram::LINKED_COMPACTION_DOMAIN_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkedCompactionPlan {
    pub compaction: CompactionPlan,
    pub source_grid: Option<LinkedSourceGridPlan>,
    pub linked_marks: LinkedMarkRecipe,
    pub projection_axes: [Axis; 2],
    pub ellipse_definition_id: &'static str,
    pub domain_bytes: u64,
    pub histogram_bytes: u64,
    pub distribution: LinkedDistribution,
    /// Additional retained payload, and the bytes of a requested full prefix inspection.
    pub cumulative_bytes: u64,
    /// Additional retained payload, and the bytes for explicit rank-summary inspection.
    pub equal_tail_bytes: u64,
    /// Additional retained projection density storage when requested.
    pub density_bytes: u64,
    pub histogram_chart: Option<HistogramChartPlan>,
    pub secondary_chart: Option<HistogramChartPlan>,
    pub indirect_arguments_bytes: u64,
    pub view_settings_bytes: u64,
    pub color_bytes: u64,
    /// Logical payload size of all simultaneously retained graph resources.
    /// The supplied projection and framebuffer are included.
    pub peak_resident_bytes: u64,
    pub automatic_readback_bytes: u64,
}

impl LinkedCompactionPlan {
    /// Stages shared by histogram and cumulative modes.
    pub const STAGES: [&'static str; 8] = [
        "count selection and projection guards",
        "prefix counts",
        "scatter selected rows",
        "reduce compacted bounds indirectly",
        "decode bounds",
        "prepare linked domain and indirect arguments",
        "dispatch linked histogram indirectly",
        "draw linked panels",
    ];

    /// Stages in submission order, including each optional dispatch, the
    /// source grid and the passes of attached consumer charts.
    pub fn stages(&self) -> impl Iterator<Item = &'static str> {
        let (before_draw, draw) = Self::STAGES.split_at(Self::STAGES.len() - 1);
        let indexed = self.source_grid.is_some();
        before_draw
            .iter()
            .copied()
            .map(move |stage| {
                if indexed && stage == "scatter selected rows" {
                    "scatter selected rows and source index"
                } else {
                    stage
                }
            })
            .chain(
                (self.distribution == LinkedDistribution::Cumulative)
                    .then_some("prefix linked histogram"),
            )
            .chain((self.equal_tail_bytes > 0).then_some("reduce linked equal-tail rank bins"))
            .chain((self.density_bytes > 0).then_some("reduce linked projection density"))
            .chain(draw.iter().copied())
            .chain(indexed.then_some("draw linked source grid"))
            .chain(
                [self.histogram_chart, self.secondary_chart]
                    .into_iter()
                    .flatten()
                    .flat_map(HistogramChartPlan::stages),
            )
    }

    pub fn brush_stages(&self) -> impl Iterator<Item = &'static str> {
        self.stages().skip(6).map(|pass| match pass {
            "dispatch linked histogram indirectly" => {
                "dispatch linked selected histogram indirectly"
            }
            "reduce linked projection density" => "reduce linked selected projection density",
            pass => pass,
        })
    }
}

/// Reusable device graph bound to one checked projection and one viewport.
pub struct LinkedCompaction {
    owner: Arc<DeviceOwner>,
    plan: LinkedCompactionPlan,
    selection: Compaction,
    setup: Pass,
    surface: LinkedSurface,
    ready: bool,
}

impl LinkedCompaction {
    pub fn plan(&self) -> LinkedCompactionPlan {
        let mut plan = self.plan;
        let views = self.surface.histogram_charts();
        plan.histogram_chart = views.primary;
        plan.secondary_chart = views.secondary;
        plan.peak_resident_bytes += views.additional_peak_bytes;
        plan
    }

    pub fn histogram_recipe(&self) -> &LinkedHistogramRecipe {
        self.surface.histogram_recipe()
    }

    /// A surface becomes available after the first successful selection.
    /// Use the existing linked camera, brush and inspection APIs on it.
    pub fn surface(&self) -> Option<&LinkedSurface> {
        self.ready.then_some(&self.surface)
    }

    fn validate_owner(&self, runtime: &Runtime) -> VizResult<()> {
        if !Arc::ptr_eq(&self.owner, &runtime.owner) {
            return Err(error(
                "linked compaction belongs to a different runtime device",
            ));
        }
        Ok(())
    }
}

impl Runtime {
    /// Allocate a reusable compacted linked graph for an admitted projection.
    pub fn prepare_linked_compaction(
        &self,
        projection: &ResidentProjection,
        size: [u32; 2],
        angles: [f32; 2],
    ) -> VizResult<LinkedCompaction> {
        self.prepare_linked_compaction_with_distribution(
            projection,
            size,
            angles,
            LinkedDistribution::Histogram,
        )
    }

    /// Allocate a reusable compacted graph with an optional cumulative distribution.
    pub fn prepare_linked_compaction_with_distribution(
        &self,
        projection: &ResidentProjection,
        size: [u32; 2],
        angles: [f32; 2],
        distribution: LinkedDistribution,
    ) -> VizResult<LinkedCompaction> {
        self.prepare_linked_compaction_with_options(
            projection,
            size,
            angles,
            LinkedViewOptions {
                distribution,
                equal_tail: false,
            },
        )
    }

    /// Allocate the requested checked linked summaries alongside stable compaction.
    pub fn prepare_linked_compaction_with_options(
        &self,
        projection: &ResidentProjection,
        size: [u32; 2],
        angles: [f32; 2],
        options: LinkedViewOptions,
    ) -> VizResult<LinkedCompaction> {
        self.prepare_linked_graph(projection, size, angles, options, None, false)
    }

    /// Retain the ordinal maps and draw one texel per accepted input in
    /// original projection order. Columns must divide the row count exactly.
    pub fn prepare_linked_compaction_with_source_grid(
        &self,
        projection: &ResidentProjection,
        size: [u32; 2],
        angles: [f32; 2],
        options: LinkedViewOptions,
        columns: u32,
    ) -> VizResult<LinkedCompaction> {
        self.prepare_linked_graph(projection, size, angles, options, Some(columns), false)
    }

    /// Allocate a reusable density projection with optional ordinal source grid.
    pub fn prepare_linked_compaction_with_density(
        &self,
        projection: &ResidentProjection,
        size: [u32; 2],
        angles: [f32; 2],
        options: LinkedViewOptions,
        source_grid_columns: Option<u32>,
    ) -> VizResult<LinkedCompaction> {
        self.prepare_linked_graph(projection, size, angles, options, source_grid_columns, true)
    }

    fn prepare_linked_graph(
        &self,
        projection: &ResidentProjection,
        size: [u32; 2],
        angles: [f32; 2],
        options: LinkedViewOptions,
        columns: Option<u32>,
        projection_density: bool,
    ) -> VizResult<LinkedCompaction> {
        use wgpu::BufferUsages as Usage;

        if !Arc::ptr_eq(&self.owner, &projection.owner) {
            return Err(error("projection belongs to a different runtime device"));
        }
        let plan = projection.plan();
        self.validate_linked_plan(projection.resident(), plan, size, angles)?;
        let equal_tail = Self::linked_equal_tail(plan, options)?;
        if self
            .device_handle()
            .limits()
            .max_storage_buffers_per_shader_stage
            < 5
        {
            return Err(error(
                "linked compaction requires five storage bindings per shader stage",
            ));
        }

        let source_grid = columns
            .map(|columns| {
                LinkedSourceGridPlan::new(
                    plan.rows,
                    columns,
                    self.device_handle().limits().max_texture_dimension_2d,
                )
            })
            .transpose()?;
        let selection = if source_grid.is_some() {
            self.prepare_indexed_compaction(projection.resident())?
        } else {
            self.prepare_compaction(projection.resident())?
        };
        let buffer = |label, size, usage| {
            self.device_handle().create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let domain = buffer("compacted linked domain", DOMAIN_BYTES, Usage::STORAGE);
        let arguments = buffer(
            "compacted linked dispatch and draw arguments",
            LINKED_ARGUMENT_BYTES,
            Usage::STORAGE | Usage::INDIRECT,
        );
        let shader = self
            .device_handle()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("compacted linked graph setup"),
                source: wgpu::ShaderSource::Wgsl(LinkedProgram::COMPACT_LINKED_SHADER.into()),
            });
        let linked_marks = LinkedProgram::mark_recipe(plan.rows);
        let setup = Pass::new(
            self.device_handle(),
            &shader,
            linked_marks.setup_entry,
            &[
                ("count", &selection.count),
                ("bounds", &selection.bounds),
                ("guard", &selection.guard),
                ("domain", &domain),
                ("linkedArguments", &arguments),
            ],
        )?;
        let surface = self.build_linked_surface(
            LinkedInput {
                rows: &selection.rows,
                domain: &domain,
                counted: Some(CountedLinked {
                    count: &selection.count,
                    arguments: &arguments,
                    source_grid: source_grid
                        .zip(selection.source_index_buffer())
                        .map(|(plan, index)| GridInput { plan, index }),
                }),
                projection_density,
                checked_plan: projection.resident().checked_linked_plan.as_ref(),
            },
            plan,
            size,
            angles,
            options,
            equal_tail,
        )?;
        let compaction = selection.plan();
        let links = plan
            .links
            .as_ref()
            .ok_or_else(|| error("missing linked views"))?;
        let histogram_bytes = links.words() as u64 * 4;
        let cumulative_bytes = surface.cumulative_bytes();
        let equal_tail_bytes = surface
            .equal_tail_recipe()
            .map_or(0, |recipe| recipe.summary_bytes);
        let density_bytes = surface.density_recipe().map_or(0, |recipe| recipe.bytes);
        let (_, ellipse_definition_id) = LinkedProgram::compaction_shader()?;
        let color_bytes = u64::from(size[0]) * u64::from(size[1]) * 4;
        let peak_resident_bytes = compaction.input_bytes
            + compaction.output_capacity_bytes
            + compaction.source_index_bytes
            + source_grid.map_or(0, |grid| grid.settings_bytes + grid.color_bytes)
            + compaction.block_offset_bytes
            + compaction.count_bytes
            + compaction.guard_bytes
            + compaction.indirect_dispatch_bytes
            + compaction.bounds_bytes
            + compaction.selection_upload_bytes
            + DOMAIN_BYTES
            + LINKED_ARGUMENT_BYTES
            + LINKED_SETTINGS_BYTES
            + histogram_bytes
            + cumulative_bytes
            + equal_tail_bytes
            + density_bytes
            + color_bytes;
        Ok(LinkedCompaction {
            owner: self.owner.clone(),
            plan: LinkedCompactionPlan {
                compaction,
                source_grid,
                linked_marks,
                projection_axes: links.projection,
                ellipse_definition_id,
                domain_bytes: DOMAIN_BYTES,
                histogram_bytes,
                distribution: options.distribution,
                cumulative_bytes,
                equal_tail_bytes,
                density_bytes,
                histogram_chart: None,
                secondary_chart: None,
                indirect_arguments_bytes: LINKED_ARGUMENT_BYTES,
                view_settings_bytes: LINKED_SETTINGS_BYTES,
                color_bytes,
                peak_resident_bytes,
                automatic_readback_bytes: 0,
            },
            selection,
            setup,
            surface,
            ready: false,
        })
    }

    /// Attach to a compacted graph before or after its first selection.
    pub fn attach_compacted_histogram_chart(
        &self,
        graph: &mut LinkedCompaction,
        chart: &HistogramChart,
        size: [u32; 2],
    ) -> VizResult<()> {
        self.attach_compacted_histogram_chart_at(graph, LinkedChartSlot::Primary, chart, size)
    }

    pub fn attach_compacted_histogram_chart_at(
        &self,
        graph: &mut LinkedCompaction,
        slot: LinkedChartSlot,
        chart: &HistogramChart,
        size: [u32; 2],
    ) -> VizResult<()> {
        graph.validate_owner(self)?;
        self.attach_histogram_chart_at(&mut graph.surface, slot, chart, size)
    }

    pub fn attach_compacted_density_line_chart(
        &self,
        graph: &mut LinkedCompaction,
        chart: &HistogramChart,
        line: DensityLine,
        size: [u32; 2],
    ) -> VizResult<()> {
        self.attach_compacted_density_line_chart_at(
            graph,
            LinkedChartSlot::Primary,
            chart,
            line,
            size,
        )
    }

    pub fn attach_compacted_density_line_chart_at(
        &self,
        graph: &mut LinkedCompaction,
        slot: LinkedChartSlot,
        chart: &HistogramChart,
        line: DensityLine,
        size: [u32; 2],
    ) -> VizResult<()> {
        graph.validate_owner(self)?;
        self.attach_density_line_chart_at(&mut graph.surface, slot, chart, line, size)
    }

    /// Replace one rendered consumer while retaining the compacted graph and
    /// its independent peer. The same sealed port checks apply as on a direct
    /// linked surface.
    pub fn replace_compacted_linked_chart_at(
        &self,
        graph: &mut LinkedCompaction,
        slot: LinkedChartSlot,
        expected: HistogramChartRevision,
        chart: &HistogramChart,
        line: Option<DensityLine>,
        size: [u32; 2],
    ) -> VizResult<LinkedChartReplacement> {
        graph.validate_owner(self)?;
        if !graph.ready {
            return Err(error("linked compaction requires a submitted selection"));
        }
        self.replace_linked_chart_at(&mut graph.surface, slot, expected, chart, line, size)
    }

    pub fn detach_compacted_histogram_chart(&self, graph: &mut LinkedCompaction) -> VizResult<()> {
        self.detach_compacted_histogram_chart_at(graph, LinkedChartSlot::Primary)
    }

    pub fn detach_compacted_histogram_chart_at(
        &self,
        graph: &mut LinkedCompaction,
        slot: LinkedChartSlot,
    ) -> VizResult<()> {
        graph.validate_owner(self)?;
        self.detach_histogram_chart_at(&mut graph.surface, slot)
    }

    /// Select, compact, update bounds and histogram, then render in one submission.
    pub fn select_linked_compaction(
        &self,
        graph: &mut LinkedCompaction,
        selection: SelectionBox,
    ) -> VizResult<()> {
        self.select_linked_predicate(graph, selection, CompactionShape::Box)
    }

    /// Compact with the supplied shape on the checked chart projection axes.
    pub fn select_linked_predicate(
        &self,
        graph: &mut LinkedCompaction,
        selection: SelectionBox,
        shape: CompactionShape,
    ) -> VizResult<()> {
        graph.validate_owner(self)?;
        let mut encoder =
            self.device_handle()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("resident compaction and indirect linked draw"),
                });
        graph.selection.encode_selection(
            selection,
            shape,
            graph.plan.projection_axes,
            &mut encoder,
        )?;
        graph.selection.encode_bounds(&mut encoder);
        graph
            .setup
            .encode(&mut encoder, |pass| pass.dispatch_workgroups(1, 1, 1));
        self.submit_linked_full(&graph.surface, encoder)?;
        graph.ready = true;
        Ok(())
    }

    /// Read exactly one inverse word. An excluded row has no compacted slot.
    /// This query describes compaction membership, independent of any brush
    /// and the separately inspectable projection guard.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_linked_source_row(
        &self,
        graph: &LinkedCompaction,
        ordinal: usize,
    ) -> VizResult<Option<usize>> {
        graph.validate_owner(self)?;
        let capacity = graph.plan.compaction.capacity_rows;
        if !graph.ready || ordinal >= capacity {
            return Err(error(
                "source row needs a current selection and a valid projected ordinal",
            ));
        }
        let index = graph
            .selection
            .source_index_buffer()
            .ok_or_else(|| error("source grid was not requested"))?;
        let offset = (capacity + ordinal) as u64 * LinkedProgram::COMPACTION_WORD_BYTES;
        self.read_words_at(index, offset, 1, |words| (words[0] as usize).checked_sub(1))
    }

    /// Explicitly export the source-grid image with row padding removed.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_linked_source_grid_rgba(&self, graph: &LinkedCompaction) -> VizResult<Vec<u8>> {
        graph.validate_owner(self)?;
        self.read_source_grid_rgba(
            graph
                .surface()
                .ok_or_else(|| error("linked compaction has no selection"))?,
        )
    }

    /// Explicitly inspect the compacted row count and rejected projection guards.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_linked_compaction(
        &self,
        graph: &LinkedCompaction,
    ) -> VizResult<LinkedCompactionInspection> {
        graph.validate_owner(self)?;
        if !graph.ready {
            return Err(error("linked compaction has no selection"));
        }
        let rows = self.read_words(&graph.selection.count, 1, |words| words[0])?;
        let projection_errors = self.read_words(&graph.selection.guard, 1, |words| words[0])?;
        Ok(LinkedCompactionInspection {
            rows,
            projection_errors,
        })
    }

    /// Explicitly inspect exact XYZ extrema of the last selected batch.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_linked_compaction_bounds(
        &self,
        graph: &LinkedCompaction,
    ) -> VizResult<Option<SelectionBox>> {
        graph.validate_owner(self)?;
        if !graph.ready {
            return Err(error("linked compaction has no selection"));
        }
        if self.read_words(&graph.selection.count, 1, |words| words[0])? == 0 {
            return Ok(None);
        }
        self.read_words(&graph.selection.bounds, 6, |words| {
            Some(SelectionBox {
                min: std::array::from_fn(|axis| f32::from_bits(words[axis])),
                max: std::array::from_fn(|axis| f32::from_bits(words[axis + 3])),
            })
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkedCompactionInspection {
    pub rows: u32,
    pub projection_errors: u32,
}
