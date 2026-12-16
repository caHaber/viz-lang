//! Bounded writes into an input allocation shared by subsequent dispatches.
use crate::{OwnedBuffer, ResidentProjection, Runtime, Uploaded, error};
use viz_lang_compiler::{DevicePlan, GpuKernel, VizResult};

/// A partially filled device input with a declared row count.
pub struct StreamInput {
    input: Uploaded,
    written_rows: usize,
}

impl StreamInput {
    /// Allow dispatch only once the caller has validated the stream and all rows
    /// have been queued. Dispatch submits any pending writes in queue order.
    pub fn finish(self) -> VizResult<Uploaded> {
        if self.written_rows != self.input.rows {
            return Err(error("stream ended before filling the input allocation"));
        }
        Ok(self.input)
    }
}

impl Runtime {
    /// Allocate row-major storage for a stream with a known final row count.
    pub fn allocate_stream_input(&self, rows: usize, columns: usize) -> VizResult<StreamInput> {
        let size = rows
            .checked_mul(columns)
            .and_then(|words| words.checked_mul(4))
            .ok_or_else(|| error("stream input size overflow"))? as u64;
        let limits = self.device_handle().limits();
        if size == 0
            || size > limits.max_buffer_size
            || size > limits.max_storage_buffer_binding_size
        {
            return Err(error(
                "stream input exceeds device storage limits or is empty",
            ));
        }
        let buffer = self.device_handle().create_buffer(&wgpu::BufferDescriptor {
            label: Some("viz-lang streamed input"),
            size,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        Ok(StreamInput {
            input: Uploaded {
                backing: OwnedBuffer::new(buffer, &self.owner),
                rows,
                columns,
            },
            written_rows: 0,
        })
    }

    /// Append complete packed rows. The queue copies the slice before returning,
    /// so the caller can reuse its source memory immediately.
    /// Flush periodically to bound the amount of pending driver staging.
    pub fn write_stream_input(&self, stream: &mut StreamInput, words: &[u32]) -> VizResult<()> {
        stream.input.backing.validate_owner(self)?;
        let columns = stream.input.columns;
        if !words.len().is_multiple_of(columns) {
            return Err(error("invalid streamed input stride"));
        }
        let rows = words.len() / columns;
        let end = stream
            .written_rows
            .checked_add(rows)
            .filter(|&end| end <= stream.input.rows)
            .ok_or_else(|| error("stream write exceeds its input allocation"))?;
        if !words.is_empty() {
            let offset = (stream.written_rows * columns * 4) as u64;
            self.queue_handle().write_buffer(
                &stream.input.buffer,
                offset,
                bytemuck::cast_slice(words),
            );
        }
        stream.written_rows = end;
        Ok(())
    }

    /// Project a fully validated stream in place, without a second input upload.
    pub fn dispatch_stream_linked_projection(
        &mut self,
        kernel: &GpuKernel,
        plan: &DevicePlan,
        stream: StreamInput,
    ) -> VizResult<ResidentProjection> {
        stream.input.backing.validate_owner(self)?;
        let input = stream.finish()?;
        if input.rows != plan.rows || input.columns != kernel.columns {
            return Err(error(
                "stream input shape does not match the linked projection",
            ));
        }
        Self::validate_linked_projection(kernel, plan, input.rows * input.columns)?;
        self.project_linked_input(kernel, plan, &input)
    }

    /// Submit pending writes and wait for completion without a device readback.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn flush_stream_input(&self) -> VizResult<()> {
        self.queue_handle().submit([]);
        self.wait()
    }
}
