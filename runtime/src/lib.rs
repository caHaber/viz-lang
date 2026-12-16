#![forbid(unsafe_code)]

//! Native and WebGPU execution for checked viz-lang kernels.

use std::collections::HashMap;
use viz_lang_compiler::{Diagnostic, GpuKernel, Precision, Stage, VizResult};
use wgpu::util::DeviceExt;

fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_GPU_RUNTIME", message)
}

/// Input storage that can be reused for multiple dispatches.
pub struct Uploaded {
    pub buffer: wgpu::Buffer,
    pub rows: usize,
    pub columns: usize,
}

/// A GPU resident result. Each row is one vec4 mark or aggregate.
pub struct Resident {
    pub buffer: wgpu::Buffer,
    pub rows: usize,
    pub marks: usize,
    pub precision: Precision,
    pub byte_len: u64,
}

pub struct Runtime {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter: wgpu::AdapterInfo,
    pipelines: HashMap<String, wgpu::ComputePipeline>,
    pub(crate) mesh_pipelines: [std::sync::OnceLock<mesh::Pipelines>; 3],
}

impl Runtime {
    pub async fn new() -> VizResult<Self> {
        let instance = wgpu::Instance::default();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
            .map_err(|e| error(format!("could not acquire a GPU adapter: {e}")))?;
        let info = adapter.get_info();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|e| error(format!("could not create GPU device: {e}")))?;
        Ok(Self {
            device,
            queue,
            adapter: info,
            pipelines: HashMap::new(),
            mesh_pipelines: std::array::from_fn(|_| std::sync::OnceLock::new()),
        })
    }

    /// Wait for work already submitted on this device. No data is mapped.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn wait(&self) -> VizResult<()> {
        self.device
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
        if bytes as u64 > self.device.limits().max_storage_buffer_binding_size {
            return Err(error("input exceeds the device storage-buffer limit"));
        }
        let buffer = if words.is_empty() {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("viz-lang empty input"),
                size: 4,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        } else {
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("viz-lang input"),
                    contents: bytemuck::cast_slice(words),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                })
        };
        Ok(Uploaded {
            buffer,
            rows: words.len() / columns,
            columns,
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

    /// Dispatch against a previously uploaded input allocation.
    pub fn dispatch_uploaded(
        &mut self,
        kernel: &GpuKernel,
        input: &Uploaded,
        groups: Option<usize>,
    ) -> VizResult<Resident> {
        if input.rows == 0
            || input.rows > kernel.abi().max_rows
            || kernel.workgroup != viz_lang_compiler::webgpu::WORKGROUP
        {
            return Err(error("invalid row count or workgroup size for this kernel"));
        }
        if input.columns != kernel.columns {
            return Err(error("uploaded input stride does not match kernel columns"));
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
        if workgroups as u64 > self.device.limits().max_compute_workgroups_per_dimension as u64 {
            return Err(error("dispatch exceeds the device workgroup limit"));
        }
        let byte_len = rows
            .checked_mul(16)
            .ok_or_else(|| error("output size overflow"))? as u64;
        if byte_len > self.device.limits().max_storage_buffer_binding_size {
            return Err(error("output exceeds the device storage-buffer limit"));
        }
        let pipeline = if let Some(p) = self.pipelines.get(&kernel.id) {
            p
        } else {
            let module = self
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("viz-lang kernel"),
                    source: wgpu::ShaderSource::Wgsl(kernel.wgsl.clone().into()),
                });
            let p = self
                .device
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
            self.pipelines.insert(kernel.id.clone(), p);
            self.pipelines.get(&kernel.id).unwrap()
        };
        let output = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viz-lang resident output"),
            size: byte_len.max(16),
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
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
        let mut encoder = self
            .device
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
        self.queue.submit(Some(encoder.finish()));
        Ok(Resident {
            buffer: output,
            rows,
            marks: kernel.marks,
            precision: kernel.precision,
            byte_len,
        })
    }

    /// Explicit native diagnostic readback. Normal rendering stays GPU resident.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read(&self, resident: &Resident) -> VizResult<Vec<[u32; 4]>> {
        use std::sync::mpsc;
        let size = resident.byte_len.max(16);
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viz-lang diagnostic readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("viz-lang readback"),
            });
        encoder.copy_buffer_to_buffer(&resident.buffer, 0, &staging, 0, size);
        self.queue.submit(Some(encoder.finish()));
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
        let words: &[u32] = bytemuck::cast_slice(&mapped);
        Ok(words[..resident.rows * 4].as_chunks::<4>().0.to_vec())
    }
}

pub mod linked;
pub mod mesh;
pub use linked::LinkedSurface;
