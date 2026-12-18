#![forbid(unsafe_code)]

//! Native and WebGPU execution for checked viz-lang kernels.

use std::{collections::HashMap, ops::Deref, sync::Arc};
use viz_lang_compiler::{Diagnostic, GpuKernel, Precision, Stage, VizResult};
use wgpu::util::DeviceExt;

mod adapter;

fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_GPU_RUNTIME", message)
}

/// Run native device work inside internal, out-of-memory and validation error
/// scopes. A device error takes precedence over the operation's own result.
// Native wgpu-core records these errors on the calling thread and its pop
// returns a ready future, so each scope is polled once: an unsupported backend
// fails closed without waiting for submitted queue work.
#[cfg(not(target_arch = "wasm32"))]
fn device_checked<T>(
    device: &wgpu::Device,
    operation: &str,
    run: impl FnOnce() -> VizResult<T>,
) -> VizResult<T> {
    use std::{
        future::Future,
        pin::pin,
        task::{Context, Poll, Waker},
    };
    use wgpu::ErrorFilter::{Internal, OutOfMemory, Validation};

    let scopes = [Internal, OutOfMemory, Validation].map(|filter| device.push_error_scope(filter));
    let value = run();
    let mut first_error = None;
    let mut context = Context::from_waker(Waker::noop());
    for scope in scopes.into_iter().rev() {
        let fault = match pin!(scope.pop()).poll(&mut context) {
            Poll::Ready(None) => None,
            Poll::Ready(Some(fault)) => {
                Some(error(format!("could not submit {operation}: {fault}")))
            }
            Poll::Pending => Some(error(format!(
                "{operation} requires synchronous native GPU validation"
            ))),
        };
        first_error = first_error.or(fault);
    }
    match first_error {
        Some(error) => Err(error),
        None => value,
    }
}

/// The browser's WebGPU host owns its asynchronous error scopes.
#[cfg(target_arch = "wasm32")]
fn device_checked<T>(
    _: &wgpu::Device,
    _: &str,
    run: impl FnOnce() -> VizResult<T>,
) -> VizResult<T> {
    run()
}

/// Read-only access to a GPU buffer handle owned by a runtime result.
pub struct BufferHandle {
    pub buffer: wgpu::Buffer,
}

struct OwnedBuffer {
    handle: BufferHandle,
    owner: Arc<DeviceOwner>,
}

impl OwnedBuffer {
    fn new(buffer: wgpu::Buffer, owner: &Arc<DeviceOwner>) -> Self {
        Self {
            handle: BufferHandle { buffer },
            owner: owner.clone(),
        }
    }

    fn validate_owner(&self, runtime: &Runtime) -> VizResult<()> {
        if !Arc::ptr_eq(&self.owner, &runtime.owner) {
            return Err(error("buffer belongs to a different runtime device"));
        }
        Ok(())
    }
}

/// Input storage that can be reused for multiple dispatches.
pub struct Uploaded {
    backing: OwnedBuffer,
    pub rows: usize,
    pub columns: usize,
}

impl Deref for Uploaded {
    type Target = BufferHandle;

    fn deref(&self) -> &Self::Target {
        &self.backing.handle
    }
}

/// A GPU resident result. Each row is one vec4 mark or aggregate.
pub struct Resident {
    backing: OwnedBuffer,
    pub rows: usize,
    pub marks: usize,
    pub precision: Precision,
    pub byte_len: u64,
    checked_linked_plan: Option<Arc<viz_lang_compiler::DevicePlan>>,
}

impl Deref for Resident {
    type Target = BufferHandle;

    fn deref(&self) -> &Self::Target {
        &self.backing.handle
    }
}

/// Read-only access to the color texture of a runtime surface.
pub struct ColorTarget {
    pub color: wgpu::Texture,
}

/// A device-owned projection admitted to the linked compaction path.
pub struct ResidentProjection {
    resident: Resident,
    owner: Arc<DeviceOwner>,
    plan: Arc<viz_lang_compiler::DevicePlan>,
}

impl ResidentProjection {
    pub fn resident(&self) -> &Resident {
        &self.resident
    }
    pub fn plan(&self) -> &viz_lang_compiler::DevicePlan {
        &self.plan
    }
}

struct DeviceOwner {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

pub struct Runtime {
    owner: Arc<DeviceOwner>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter: wgpu::AdapterInfo,
    pipelines: HashMap<String, wgpu::ComputePipeline>,
    pub(crate) supports_indirect: bool,
    linked_pipelines: std::sync::Mutex<Option<linked::Pipelines>>,
    pub(crate) mesh_pipelines: [std::sync::OnceLock<mesh::Pipelines>; 3],
}

fn validate_projection_words(upload: &Uploaded) -> VizResult<u64> {
    let bytes = (upload.rows as u64)
        .checked_mul(16)
        .ok_or_else(|| error("raw projection shape overflow"))?;
    if !(1..=viz_lang_compiler::webgpu::MAX_GPU_PAIRS).contains(&upload.rows)
        || upload.columns != 4
        || upload.buffer.size() != bytes
    {
        return Err(error("expected a nonempty four-word f32 projection upload"));
    }
    Ok(bytes)
}

impl Runtime {
    pub async fn new() -> VizResult<Self> {
        let adapter::Opened {
            info,
            device,
            queue,
            supports_indirect,
        } = adapter::open().await?;
        Ok(Self {
            owner: Arc::new(DeviceOwner {
                device: device.clone(),
                queue: queue.clone(),
            }),
            device,
            queue,
            adapter: info,
            pipelines: HashMap::new(),
            supports_indirect,
            linked_pipelines: std::sync::Mutex::new(None),
            mesh_pipelines: std::array::from_fn(|_| std::sync::OnceLock::new()),
        })
    }

    fn device_handle(&self) -> &wgpu::Device {
        &self.owner.device
    }

    fn queue_handle(&self) -> &wgpu::Queue {
        &self.owner.queue
    }

    /// Wait for work already submitted on this device. No data is mapped.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn wait(&self) -> VizResult<()> {
        self.device_handle()
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .map_err(|e| error(format!("GPU poll failed: {e}")))?;
        Ok(())
    }

    /// Upload row-major u32 words. `columns` is the stride expected by a kernel.
    pub fn upload(&self, words: &[u32], columns: usize) -> VizResult<Uploaded> {
        if columns == 0 || !words.len().is_multiple_of(columns) {
            return Err(error(
                "input word count must be divisible by a nonzero column count",
            ));
        }
        let bytes = words
            .len()
            .checked_mul(4)
            .ok_or_else(|| error("input size overflow"))?;
        if bytes as u64
            > self
                .device_handle()
                .limits()
                .max_storage_buffer_binding_size
        {
            return Err(error("input exceeds the device storage-buffer limit"));
        }
        let buffer = if words.is_empty() {
            self.device_handle().create_buffer(&wgpu::BufferDescriptor {
                label: Some("viz-lang empty input"),
                size: 4,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            })
        } else {
            self.device_handle()
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("viz-lang input"),
                    contents: bytemuck::cast_slice(words),
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_DST
                        | wgpu::BufferUsages::COPY_SRC,
                })
        };
        Ok(Uploaded {
            backing: OwnedBuffer::new(buffer, &self.owner),
            rows: words.len() / columns,
            columns,
        })
    }

    /// Interpret an upload from this runtime as raw f32 projection rows.
    /// The caller supplies XYZ float bits and the W validity/status lane
    /// expected by the projection consumer. This does not evaluate a chart.
    pub fn projection_from_upload(&self, upload: Uploaded) -> VizResult<Resident> {
        upload.backing.validate_owner(self)?;
        let byte_len = validate_projection_words(&upload)?;
        Ok(Resident {
            backing: upload.backing,
            rows: upload.rows,
            marks: 1,
            precision: Precision::F32,
            byte_len,
            checked_linked_plan: None,
        })
    }

    pub fn dispatch(
        &mut self,
        kernel: &GpuKernel,
        words: &[u32],
        groups: Option<usize>,
    ) -> VizResult<Resident> {
        let input = self.upload(words, kernel.columns)?;
        self.dispatch_uploaded(kernel, &input, groups)
    }

    /// Project checked row words for a subsequent resident linked compaction.
    pub fn dispatch_linked_projection(
        &mut self,
        kernel: &GpuKernel,
        plan: &viz_lang_compiler::DevicePlan,
        words: &[u32],
    ) -> VizResult<ResidentProjection> {
        Self::validate_linked_projection(kernel, plan, words.len())?;
        let input = self.upload(words, kernel.columns)?;
        self.project_linked_input(kernel, plan, &input)
    }

    fn validate_linked_projection(
        kernel: &GpuKernel,
        plan: &viz_lang_compiler::DevicePlan,
        words: usize,
    ) -> VizResult<()> {
        let links = plan
            .links
            .as_ref()
            .ok_or_else(|| error("plan has no linked views"))?;
        if kernel.columns == 0
            || kernel.stage != Stage::Project
            || kernel.precision != Precision::F32
            || kernel.marks != 1
            || !kernel.obligations.is_empty()
            || kernel.shader_hash != viz_lang_compiler::hash(&kernel.wgsl)
            || plan.kernel != kernel.id
            || plan.stage != kernel.stage
            || plan.precision != kernel.precision
            || plan.linked_program.is_none()
            || plan.linked_program != kernel.linked_program
            || !(4..=128).contains(&links.bins)
            || links.projection[0] == links.projection[1]
            || !(1..=viz_lang_compiler::webgpu::MAX_GPU_PAIRS).contains(&plan.rows)
            || !plan.resident
            || plan.rows.checked_mul(kernel.columns) != Some(words)
        {
            return Err(error(
                "expected a matching checked linked projection and input shape",
            ));
        }
        Ok(())
    }

    fn project_linked_input(
        &mut self,
        kernel: &GpuKernel,
        plan: &viz_lang_compiler::DevicePlan,
        input: &Uploaded,
    ) -> VizResult<ResidentProjection> {
        let mut resident = self.dispatch_uploaded(kernel, input, None)?;
        let plan = Arc::new(plan.clone());
        resident.checked_linked_plan = Some(plan.clone());
        Ok(ResidentProjection {
            resident,
            owner: self.owner.clone(),
            plan,
        })
    }

    /// Dispatch against a previously uploaded input allocation.
    pub fn dispatch_uploaded(
        &mut self,
        kernel: &GpuKernel,
        input: &Uploaded,
        groups: Option<usize>,
    ) -> VizResult<Resident> {
        self.dispatch_uploaded_target(kernel, input, groups, None)
    }

    fn dispatch_uploaded_target(
        &mut self,
        kernel: &GpuKernel,
        input: &Uploaded,
        groups: Option<usize>,
        target: Option<&Resident>,
    ) -> VizResult<Resident> {
        input.backing.validate_owner(self)?;
        if input.rows == 0
            || input.rows > kernel.abi().max_rows
            || kernel.workgroup != viz_lang_compiler::webgpu::WORKGROUP
        {
            return Err(error("invalid row count or workgroup size for this kernel"));
        }
        if input.columns != kernel.columns
            || input
                .rows
                .checked_mul(input.columns)
                .and_then(|words| words.checked_mul(4))
                != usize::try_from(input.buffer.size()).ok()
        {
            return Err(error(
                "uploaded input shape does not match kernel columns and buffer",
            ));
        }
        let (rows, workgroups) = if kernel.stage == Stage::Reduce {
            let groups =
                groups.ok_or_else(|| error("reduction dispatch requires a group count"))?;
            if groups == 0 || groups > input.rows {
                return Err(error(
                    "reduction group count must be between one and the input row count",
                ));
            }
            (
                groups
                    .checked_mul(kernel.marks)
                    .ok_or_else(|| error("output row count overflow"))?,
                groups,
            )
        } else {
            if groups.is_some() {
                return Err(error("groups are only valid for reduction kernels"));
            }
            (
                input
                    .rows
                    .checked_mul(kernel.marks)
                    .ok_or_else(|| error("output row count overflow"))?,
                input.rows.div_ceil(kernel.workgroup),
            )
        };
        if workgroups as u64
            > self
                .device_handle()
                .limits()
                .max_compute_workgroups_per_dimension as u64
        {
            return Err(error("dispatch exceeds the device workgroup limit"));
        }
        let byte_len = rows
            .checked_mul(16)
            .ok_or_else(|| error("output size overflow"))? as u64;
        if byte_len
            > self
                .device_handle()
                .limits()
                .max_storage_buffer_binding_size
        {
            return Err(error("output exceeds the device storage-buffer limit"));
        }
        if let Some(target) = target {
            target.backing.validate_owner(self)?;
            if target.rows != rows
                || target.marks != kernel.marks
                || target.precision != kernel.precision
                || target.byte_len != byte_len
                || target.buffer.size() != byte_len
                || target.checked_linked_plan.is_some()
                || target.buffer == input.buffer
            {
                return Err(error(
                    "reusable output does not match the checked dispatch shape",
                ));
            }
        }
        // Only projection code is compiled here. Titles, linked expressions
        // and proof metadata have distinct identities in the checked plan.
        let pipeline = if let Some(p) = self.pipelines.get(&kernel.wgsl) {
            p
        } else {
            let module = self
                .device_handle()
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("viz-lang kernel"),
                    source: wgpu::ShaderSource::Wgsl(kernel.wgsl.clone().into()),
                });
            let p =
                self.device_handle()
                    .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                        label: Some("viz-lang compute pipeline"),
                        layout: None,
                        module: &module,
                        entry_point: Some("main"),
                        compilation_options: Default::default(),
                        cache: None,
                    });
            if self.pipelines.len() >= 64 {
                self.pipelines.clear();
            }
            self.pipelines.insert(kernel.wgsl.clone(), p);
            self.pipelines.get(&kernel.wgsl).unwrap()
        };
        let output = target.map_or_else(
            || {
                self.device_handle().create_buffer(&wgpu::BufferDescriptor {
                    label: Some("viz-lang resident output"),
                    size: byte_len.max(16),
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::VERTEX,
                    mapped_at_creation: false,
                })
            },
            |target| target.buffer.clone(),
        );
        let bind_group = self
            .device_handle()
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("viz-lang bindings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: input.buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: output.as_entire_binding(),
                    },
                ],
            });
        let mut encoder =
            self.device_handle()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("viz-lang dispatch"),
                });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("viz-lang compute"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(workgroups as u32, 1, 1);
        }
        self.queue_handle().submit(Some(encoder.finish()));
        Ok(Resident {
            backing: OwnedBuffer::new(output, &self.owner),
            rows,
            marks: kernel.marks,
            precision: kernel.precision,
            byte_len,
            checked_linked_plan: None,
        })
    }

    /// Explicit native diagnostic readback. Normal rendering stays GPU resident.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read(&self, resident: &Resident) -> VizResult<Vec<[u32; 4]>> {
        resident.backing.validate_owner(self)?;
        let count = resident
            .rows
            .checked_mul(4)
            .ok_or_else(|| error("readback length overflow"))?;
        if (count as u64).checked_mul(4) != Some(resident.byte_len)
            || resident.byte_len != resident.buffer.size()
        {
            return Err(error("resident readback shape does not match its buffer"));
        }
        self.read_words(&resident.buffer, count, |words| {
            words.as_chunks::<4>().0.to_vec()
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read_words<T>(
        &self,
        buffer: &wgpu::Buffer,
        count: usize,
        copy: impl FnOnce(&[u32]) -> T,
    ) -> VizResult<T> {
        self.read_words_at(buffer, 0, count, copy)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read_words_at<T>(
        &self,
        buffer: &wgpu::Buffer,
        offset: u64,
        count: usize,
        copy: impl FnOnce(&[u32]) -> T,
    ) -> VizResult<T> {
        self.read_words_ranges(buffer, &[(offset, count)], copy)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read_words_ranges<T>(
        &self,
        buffer: &wgpu::Buffer,
        ranges: &[(u64, usize)],
        copy: impl FnOnce(&[u32]) -> T,
    ) -> VizResult<T> {
        let ranges = ranges
            .iter()
            .map(|&(offset, count)| (buffer, offset, count));
        self.read_buffer_ranges(ranges, copy)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read_buffer_ranges<'a, T>(
        &self,
        ranges: impl Iterator<Item = (&'a wgpu::Buffer, u64, usize)> + Clone,
        copy: impl FnOnce(&[u32]) -> T,
    ) -> VizResult<T> {
        use std::sync::mpsc;
        let size = ranges
            .clone()
            .filter(|(_, _, count)| *count != 0)
            .try_fold(0u64, |size, (buffer, offset, count)| {
                let bytes = (count as u64).checked_mul(4)?;
                if !offset.is_multiple_of(4) || offset.checked_add(bytes)? > buffer.size() {
                    return None;
                }
                size.checked_add(bytes)
            })
            .ok_or_else(|| error("invalid diagnostic readback size"))?;
        if size == 0 {
            return Ok(copy(&[]));
        }
        let staging = self.device_handle().create_buffer(&wgpu::BufferDescriptor {
            label: Some("viz-lang diagnostic readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder =
            self.device_handle()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("viz-lang readback"),
                });
        let mut destination = 0;
        for (buffer, offset, count) in ranges.filter(|(_, _, count)| *count != 0) {
            let bytes = count as u64 * 4;
            encoder.copy_buffer_to_buffer(buffer, offset, &staging, destination, bytes);
            destination += bytes;
        }
        self.queue_handle().submit(Some(encoder.finish()));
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
        let words: &[u32] = bytemuck::cast_slice(&mapped);
        Ok(copy(words))
    }
}

mod flow;
pub use flow::FlowSimulation;
mod source_grid;
pub use source_grid::LinkedSourceGridPlan;
mod compact_linked;
pub use compact_linked::{LinkedCompaction, LinkedCompactionInspection, LinkedCompactionPlan};
mod compact;
pub use compact::{Compacted, Compaction, CompactionPlan, SelectionBox};
pub use viz_lang_compiler::{CompactionShape, DensityLine};
mod stream;
pub use stream::StreamInput;
pub mod linked;
pub mod mesh;
pub use linked::{
    HistogramChartActivity, HistogramChartInspection, HistogramChartPlan, HistogramChartRevision,
    LinkedChartReplacement, LinkedChartResources, LinkedChartSlot, LinkedDensityActivity,
    LinkedDensityCell, LinkedSurface,
};
mod volume;
pub use volume::{
    ResidentVolume, ResidentVolumeColumn, VolumeColumnActivity, VolumeColumnInspection,
};

#[cfg(not(target_arch = "wasm32"))]
mod session_device;
