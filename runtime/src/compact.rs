//! Stable device-side selection of finite f32 projection rows.
use crate::{DeviceOwner, Resident, Runtime, error};
use std::sync::Arc;
use viz_lang_compiler::{
    Axis, CompactionShape, LinkedProgram, Precision, VizResult, webgpu::MAX_GPU_PAIRS,
};

const WORKGROUP: usize = LinkedProgram::COMPACTION_WORKGROUP_ROWS as usize;
const ROW_BYTES: u64 = LinkedProgram::COMPACTION_ROW_BYTES;
const COUNT_BYTES: u64 = LinkedProgram::COMPACTION_WORD_BYTES;
const INDIRECT_BYTES: u64 = LinkedProgram::COMPACTION_BOUNDS_ARGUMENT_BYTES;
const BOUNDS_BYTES: u64 = LinkedProgram::COMPACTION_BOUNDS_BYTES;
const SELECTION_BYTES: u64 = LinkedProgram::COMPACTION_SELECTION_BYTES;

/// Inclusive bounds in the original coordinate space.
#[derive(Clone, Copy, Debug)]
pub struct SelectionBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// Logical buffer sizes and transfer payloads in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompactionPlan {
    pub precision: Precision,
    pub capacity_rows: usize,
    pub workgroup_rows: usize,
    pub input_bytes: u64,
    pub output_capacity_bytes: u64,
    pub source_index_bytes: u64,
    pub block_offset_bytes: u64,
    pub count_bytes: u64,
    pub guard_bytes: u64,
    pub indirect_dispatch_bytes: u64,
    pub bounds_bytes: u64,
    pub selection_upload_bytes: u64,
    pub automatic_readback_bytes: u64,
}

pub(crate) struct Pass {
    pipeline: wgpu::ComputePipeline,
    bindings: wgpu::BindGroup,
}

impl Pass {
    pub(crate) fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        entry: &str,
        buffers: &[(&str, &wgpu::Buffer)],
    ) -> VizResult<Self> {
        let stage = LinkedProgram::COMPACTION_PASSES
            .iter()
            .chain(std::iter::once(&LinkedProgram::COMPACTION_INDEXED_SCATTER))
            .find(|stage| stage.entry == entry)
            .ok_or_else(|| error("unknown compaction pass"))?;
        let entries: Vec<_> = stage
            .bindings
            .iter()
            .map(|(binding, name)| {
                let (_, buffer) = buffers
                    .iter()
                    .find(|(provided, _)| provided == name)
                    .ok_or_else(|| error(format!("missing compaction binding {name}")))?;
                Ok(wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: buffer.as_entire_binding(),
                })
            })
            .collect::<VizResult<_>>()?;
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: None,
            module: shader,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            cache: None,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(entry),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        Ok(Self { pipeline, bindings })
    }

    pub(crate) fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        dispatch: impl FnOnce(&mut wgpu::ComputePass<'_>),
    ) {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        dispatch(&mut pass);
    }
}

/// Reusable scratch and output buffers bound to one resident projection.
pub struct Compaction {
    plan: CompactionPlan,
    blocks: u32,
    owner: Arc<DeviceOwner>,
    selection: wgpu::Buffer,
    pub(crate) rows: wgpu::Buffer,
    pub(crate) source_index: Option<wgpu::Buffer>,
    pub(crate) count: wgpu::Buffer,
    pub(crate) guard: wgpu::Buffer,
    indirect: wgpu::Buffer,
    pub(crate) bounds: wgpu::Buffer,
    count_blocks: Pass,
    prefix_blocks: Pass,
    scatter_rows: Pass,
    reduce_bounds: Pass,
    decode_bounds: Pass,
}

/// Device output of one selection. Submit external consumers before
/// starting another selection on the same workspace.
pub struct Compacted<'a> {
    workspace: &'a Compaction,
    has_bounds: bool,
}

impl Runtime {
    /// Prepare compaction of a one-mark f32 projection produced by this runtime.
    /// A row has four f32 words. XYZ are coordinates and W must equal 1 for a valid row.
    pub fn prepare_compaction(&self, input: &Resident) -> VizResult<Compaction> {
        self.prepare_compaction_variant(input, false)
    }

    /// Prepare compaction with stable forward and inverse projected-row ordinals.
    pub fn prepare_indexed_compaction(&self, input: &Resident) -> VizResult<Compaction> {
        self.prepare_compaction_variant(input, true)
    }

    fn prepare_compaction_variant(&self, input: &Resident, indexed: bool) -> VizResult<Compaction> {
        use wgpu::BufferUsages as Usage;
        input.backing.validate_owner(self)?;
        if !self.supports_indirect {
            return Err(error("compaction requires indirect GPU execution"));
        }
        let limits = self.device_handle().limits();
        let blocks = input.rows.div_ceil(WORKGROUP);
        let bytes = (input.rows as u64)
            .checked_mul(ROW_BYTES)
            .ok_or_else(|| error("compaction shape overflow"))?;
        if input.rows == 0
            || input.rows > MAX_GPU_PAIRS
            || input.marks != 1
            || input.precision != Precision::F32
            || input.byte_len != bytes
            || input.buffer.size() != bytes
            || !input.buffer.usage().contains(Usage::STORAGE)
        {
            return Err(error(
                "compaction requires a nonempty single-mark f32 projection",
            ));
        }
        let index_bytes = if indexed {
            input.rows as u64 * LinkedProgram::COMPACTION_SOURCE_INDEX_ROW_BYTES
        } else {
            0
        };
        if bytes.max(index_bytes) > limits.max_storage_buffer_binding_size
            || bytes > limits.max_buffer_size
            || blocks > limits.max_compute_workgroups_per_dimension as usize
            || WORKGROUP > limits.max_compute_workgroup_size_x as usize
            || WORKGROUP > limits.max_compute_invocations_per_workgroup as usize
            || limits.max_storage_buffers_per_shader_stage < if indexed { 4 } else { 3 }
            || limits.max_compute_workgroup_storage_size < (WORKGROUP as u32 + 7) * 4
        {
            return Err(error("compaction exceeds device limits"));
        }
        let plan = CompactionPlan {
            precision: Precision::F32,
            capacity_rows: input.rows,
            workgroup_rows: WORKGROUP,
            input_bytes: bytes,
            output_capacity_bytes: bytes,
            source_index_bytes: index_bytes,
            block_offset_bytes: blocks as u64 * COUNT_BYTES,
            count_bytes: COUNT_BYTES,
            guard_bytes: COUNT_BYTES,
            indirect_dispatch_bytes: INDIRECT_BYTES,
            bounds_bytes: BOUNDS_BYTES,
            selection_upload_bytes: SELECTION_BYTES,
            automatic_readback_bytes: 0,
        };
        let buffer = |label, size, usage| {
            self.device_handle().create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let selection = buffer(
            "compaction selection",
            SELECTION_BYTES,
            Usage::UNIFORM | Usage::COPY_DST,
        );
        let rows = buffer("compacted rows", bytes, Usage::STORAGE | Usage::COPY_SRC);
        let source_index = indexed.then(|| {
            buffer(
                "compacted source ordinals",
                index_bytes,
                Usage::STORAGE | Usage::COPY_SRC,
            )
        });
        let offsets = buffer(
            "compaction block offsets",
            plan.block_offset_bytes,
            Usage::STORAGE,
        );
        let count = buffer(
            "compacted row count",
            COUNT_BYTES,
            Usage::STORAGE | Usage::COPY_SRC,
        );
        let guard = buffer(
            "compaction projection guard",
            COUNT_BYTES,
            Usage::STORAGE | Usage::COPY_DST | Usage::COPY_SRC,
        );
        let indirect = buffer(
            "compaction indirect dispatch",
            INDIRECT_BYTES,
            Usage::STORAGE | Usage::INDIRECT,
        );
        let bounds = buffer(
            "compacted bounds",
            BOUNDS_BYTES,
            Usage::STORAGE | Usage::COPY_SRC | Usage::COPY_DST,
        );
        let (source, _) = LinkedProgram::compaction_shader()?;
        let shader = self
            .device_handle()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("stable projected row compaction"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        let pass = |entry, buffers: &[(&str, &wgpu::Buffer)]| {
            Pass::new(self.device_handle(), &shader, entry, buffers)
        };
        let resources = [
            ("projection", &input.buffer),
            ("offsets", &offsets),
            ("selection", &selection),
            ("guard", &guard),
            ("count", &count),
            ("boundsArguments", &indirect),
            ("rows", &rows),
            ("bounds", &bounds),
        ];
        let count_blocks = pass("count_blocks", &resources)?;
        let prefix_blocks = pass("prefix_blocks", &resources)?;
        let scatter_rows = if let Some(index) = &source_index {
            let mut indexed_resources = resources.to_vec();
            indexed_resources.push(("sourceIndex", index));
            pass(
                LinkedProgram::COMPACTION_INDEXED_SCATTER.entry,
                &indexed_resources,
            )?
        } else {
            pass("scatter_rows", &resources)?
        };
        let reduce_bounds = pass("reduce_bounds", &resources)?;
        let decode_bounds = pass("decode_bounds", &resources)?;
        Ok(Compaction {
            plan,
            blocks: blocks as u32,
            owner: self.owner.clone(),
            selection,
            rows,
            source_index,
            count,
            guard,
            indirect,
            bounds,
            count_blocks,
            prefix_blocks,
            scatter_rows,
            reduce_bounds,
            decode_bounds,
        })
    }

    /// Explicitly inspect the four-byte device count.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_compacted_count(&self, compacted: &Compacted<'_>) -> VizResult<usize> {
        if !Arc::ptr_eq(&self.owner, &compacted.workspace.owner) {
            return Err(error("compaction belongs to a different runtime device"));
        }
        let count = self.read_words(compacted.count_buffer(), 1, |words| words[0] as usize)?;
        if count > compacted.workspace.plan.capacity_rows {
            return Err(error("compacted count exceeds output capacity"));
        }
        Ok(count)
    }

    /// Explicitly inspect the count and the selected row payload.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_compacted_rows(&self, compacted: &Compacted<'_>) -> VizResult<Vec<[u32; 4]>> {
        let rows = self.inspect_compacted_count(compacted)?;
        self.read_words(compacted.rows_buffer(), rows * 4, |words| {
            words.as_chunks::<4>().0.to_vec()
        })
    }

    /// Explicitly inspect the count and the valid forward source-index prefix.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_compacted_indices(&self, compacted: &Compacted<'_>) -> VizResult<Vec<u32>> {
        let index = compacted
            .source_index_buffer()
            .ok_or_else(|| error("compaction source index was not requested"))?;
        let count = self.inspect_compacted_count(compacted)?;
        self.read_words(index, count, <[u32]>::to_vec)
    }

    /// Explicitly inspect the count and, for a nonempty selection, 24 bytes of bounds.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_compacted_bounds(
        &self,
        compacted: &Compacted<'_>,
    ) -> VizResult<Option<SelectionBox>> {
        let bounds = compacted
            .bounds_buffer()
            .ok_or_else(|| error("compacted bounds have not been computed"))?;
        if self.inspect_compacted_count(compacted)? == 0 {
            return Ok(None);
        }
        self.read_words(bounds, 6, |words| {
            Some(SelectionBox {
                min: std::array::from_fn(|axis| f32::from_bits(words[axis])),
                max: std::array::from_fn(|axis| f32::from_bits(words[axis + 3])),
            })
        })
    }
}

impl Compaction {
    pub fn plan(&self) -> CompactionPlan {
        self.plan
    }

    /// The retained source-index storage, populated by each successful selection.
    pub fn source_index_buffer(&self) -> Option<&wgpu::Buffer> {
        self.source_index.as_ref()
    }

    /// Retain selected rows in their original buffer order. Compare finite f32
    /// encodings exactly, with positive and negative zero equal at the bounds.
    /// Only the 32-byte selection box is uploaded.
    pub fn select(&mut self, bounds: SelectionBox) -> VizResult<Compacted<'_>> {
        self.select_by_shape(bounds, CompactionShape::Box, [Axis::X, Axis::Y])
    }

    /// Intersect a closed box with its inscribed footprint on the chosen axes.
    pub fn select_ellipse(
        &mut self,
        bounds: SelectionBox,
        axes: [Axis; 2],
    ) -> VizResult<Compacted<'_>> {
        self.select_by_shape(bounds, CompactionShape::Ellipse, axes)
    }

    fn select_by_shape(
        &mut self,
        bounds: SelectionBox,
        shape: CompactionShape,
        axes: [Axis; 2],
    ) -> VizResult<Compacted<'_>> {
        let mut encoder =
            self.owner
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("compact resident projection"),
                });
        self.encode_selection(bounds, shape, axes, &mut encoder)?;
        self.owner.queue.submit(Some(encoder.finish()));
        Ok(Compacted {
            workspace: self,
            has_bounds: false,
        })
    }

    pub(crate) fn encode_selection(
        &self,
        bounds: SelectionBox,
        shape: CompactionShape,
        axes: [Axis; 2],
        encoder: &mut wgpu::CommandEncoder,
    ) -> VizResult<()> {
        LinkedProgram::validate_compaction_shape(bounds.min, bounds.max, shape, axes)?;
        let [x0, y0, z0] = bounds.min.map(f32::to_bits);
        let [x1, y1, z1] = bounds.max.map(f32::to_bits);
        let (mode, packed_axes) = match shape {
            CompactionShape::Box => (0, 0),
            CompactionShape::Ellipse => (1, axes[0].index() | axes[1].index() << 2),
        };
        let settings = [x0, y0, z0, mode, x1, y1, z1, packed_axes];
        self.owner
            .queue
            .write_buffer(&self.selection, 0, bytemuck::cast_slice(&settings));
        encoder.clear_buffer(&self.guard, 0, None);
        self.count_blocks
            .encode(encoder, |pass| pass.dispatch_workgroups(self.blocks, 1, 1));
        self.prefix_blocks
            .encode(encoder, |pass| pass.dispatch_workgroups(1, 1, 1));
        self.scatter_rows
            .encode(encoder, |pass| pass.dispatch_workgroups(self.blocks, 1, 1));
        Ok(())
    }

    pub(crate) fn encode_bounds(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.clear_buffer(&self.bounds, 0, None);
        self.reduce_bounds.encode(encoder, |pass| {
            pass.dispatch_workgroups_indirect(&self.indirect, 0);
        });
        self.decode_bounds
            .encode(encoder, |pass| pass.dispatch_workgroups(1, 1, 1));
    }
}

impl Compacted<'_> {
    /// First capacity words map selected rows to zero-based projected source ordinals.
    /// Only the device count defines the valid forward prefix. The second capacity
    /// words map every projected row to its one-based output ordinal or zero.
    pub fn source_index_buffer(&self) -> Option<&wgpu::Buffer> {
        self.workspace.source_index_buffer()
    }

    /// The valid prefix is specified by the device count buffer. Any tail
    /// records can contain data from an earlier selection.
    pub fn rows_buffer(&self) -> &wgpu::Buffer {
        &self.workspace.rows
    }

    /// One u32 count in storage.
    pub fn count_buffer(&self) -> &wgpu::Buffer {
        &self.workspace.count
    }

    /// Three u32 dispatch sizes. X covers the selected rows in groups of 128.
    pub fn indirect_dispatch_buffer(&self) -> &wgpu::Buffer {
        &self.workspace.indirect
    }

    /// Six f32 words in storage, min XYZ followed by max XYZ.
    /// The bounds are meaningful only when the device count is nonzero.
    pub fn bounds_buffer(&self) -> Option<&wgpu::Buffer> {
        self.has_bounds.then_some(&self.workspace.bounds)
    }

    /// Compute XYZ bounds with a device-issued dispatch. An empty selection
    /// produces zero workgroups. This only adds GPU work and issues no transfers.
    pub fn compute_bounds(&mut self) {
        let workspace = self.workspace;
        let mut encoder =
            workspace
                .owner
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("indirect compacted bounds"),
                });
        workspace.encode_bounds(&mut encoder);
        workspace.owner.queue.submit(Some(encoder.finish()));
        self.has_bounds = true;
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod source_index_tests;
