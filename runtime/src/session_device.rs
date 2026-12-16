//! Bounded native session operations over the ordinary checked dispatch ABI.
use crate::{Resident, Runtime, Uploaded, error};
use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};
use viz_lang_compiler::{GpuKernel, Stage, VizResult};
use wgpu::ErrorFilter::{Internal, OutOfMemory, Validation};

// Native wgpu-core records errors on the calling thread and pops immediately.
// Poll once and fail closed on an unsupported backend. Never wait for the
// queue merely to validate an allocation or submission.
fn checked<T>(device: &wgpu::Device, run: impl FnOnce() -> VizResult<T>) -> VizResult<T> {
    let scopes = [Internal, OutOfMemory, Validation].map(|filter| device.push_error_scope(filter));
    let value = run();
    let mut first_error = None;
    let mut cx = Context::from_waker(Waker::noop());
    for scope in scopes.into_iter().rev() {
        let failure = match pin!(scope.pop()).poll(&mut cx) {
            Poll::Ready(None) => None,
            Poll::Ready(Some(e)) => Some(error(format!("GPU session operation rejected: {e}"))),
            Poll::Pending => Some(error("GPU session requires synchronous native validation")),
        };
        first_error = first_error.or(failure);
    }
    if let Some(error) = first_error {
        return Err(error);
    }
    value
}

impl Runtime {
    /// Initialize the input using the same storage layout as ordinary dispatch.
    /// Native validation is separate from queue completion.
    pub fn upload_session_rows(&self, words: &[u32], columns: usize) -> VizResult<Uploaded> {
        checked(self.device_handle(), || self.upload(words, columns))
    }

    /// Run an admitted dense map or projection into the same allocation on
    /// subsequent compatible calls. Callers check the program and proof first.
    /// No queue wait and no automatic readback.
    pub fn dispatch_session_rows(
        &mut self,
        kernel: &GpuKernel,
        input: &Uploaded,
        output: &mut Option<Resident>,
    ) -> VizResult<()> {
        if !matches!(kernel.stage, Stage::Map | Stage::Project) || kernel.linked_program.is_some() {
            return Err(error("GPU session only accepts plain maps and projections"));
        }
        let device = self.device_handle().clone();
        let result = checked(&device, || {
            self.dispatch_uploaded_target(kernel, input, None, output.as_ref())
        });
        match result {
            Ok(next) => {
                *output = Some(next);
                Ok(())
            }
            Err(error) => {
                self.pipelines.remove(&kernel.wgsl);
                Err(error)
            }
        }
    }

    /// Explicitly copy a bounded range of vec4 output records. The output
    /// words, including validity lanes, use the kernel's unchanged precision.
    pub fn inspect_session_rows(
        &self,
        resident: &Resident,
        start: usize,
        count: usize,
    ) -> VizResult<Vec<[u32; 4]>> {
        resident.backing.validate_owner(self)?;
        if !(1..=1024).contains(&count)
            || start
                .checked_add(count)
                .is_none_or(|end| end > resident.rows)
            || (resident.rows as u64).checked_mul(16) != Some(resident.byte_len)
            || resident.byte_len != resident.buffer.size()
        {
            return Err(error(
                "GPU session inspection requires 1 through 1024 retained records",
            ));
        }
        self.read_words_at(&resident.buffer, start as u64 * 16, count * 4, |words| {
            words.as_chunks::<4>().0.to_vec()
        })
    }
}
