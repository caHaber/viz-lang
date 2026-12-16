//! A checked chart consuming its producer's resident histogram.
use super::LinkedSurface;
use crate::{ColorTarget, Runtime, error};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use viz_lang_compiler::{DensityLine, DevicePlan, HistogramChart, VizResult};
use wgpu::util::DeviceExt;

/// Independent consumers of the same device projection. Existing single-view
/// methods select Primary. Both slots can use either supported source port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkedChartSlot {
    Primary,
    Secondary,
}

pub(super) struct Producer {
    pub plan: Arc<DevicePlan>,
    pub domain: wgpu::Buffer,
    pub counted: bool,
}

/// Generations of the raw histogram and its source range. A brush advances
/// only the histogram generation. Camera and row focus advance neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct HistogramChartRevision {
    /// Process-local identity of the producer surface, for rejecting a revision
    /// obtained from a different surface with the same shape and generations.
    pub producer: u64,
    pub histogram: u64,
    pub range: u64,
    pub attachment: u64,
    pub density: u64,
    pub line: u64,
}

impl HistogramChartRevision {
    pub(super) fn for_producer() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            producer: NEXT.fetch_add(1, Ordering::Relaxed),
            ..Self::default()
        }
    }
}

/// Incremental logical payload of a second chart, excluding the shared source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct HistogramChartPlan {
    pub bins: u32,
    pub size: [u32; 2],
    pub shared_histogram_bytes: u64,
    pub shared_density_bytes: u64,
    pub selector_bytes: u64,
    pub shared_domain_bytes: u64,
    pub packed_bytes: u64,
    pub marks_bytes: u64,
    pub domain_bytes: u64,
    pub settings_bytes: u64,
    pub color_bytes: u64,
    pub additional_peak_bytes: u64,
    pub initial_upload_bytes: u64,
    pub update_upload_bytes: u64,
    pub automatic_readback_bytes: u64,
}

impl HistogramChartPlan {
    pub const STAGES: [&'static str; 4] = [
        "pack resident histogram table",
        "project checked histogram chart",
        "check histogram chart domain",
        "draw histogram chart",
    ];
    pub const DENSITY_STAGES: [&'static str; 4] = [
        "pack resident density line",
        "project checked density line chart",
        "check density line chart domain",
        "draw density line chart",
    ];

    pub fn stages(self) -> [&'static str; 4] {
        if self.selector_bytes == 0 {
            Self::STAGES
        } else {
            Self::DENSITY_STAGES
        }
    }
}

/// Logical payload used by the attached charts. Add only
/// `additional_peak_bytes` to the producer's total, since its histogram,
/// density planes and domain are already counted there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct LinkedChartResources {
    pub primary: Option<HistogramChartPlan>,
    pub secondary: Option<HistogramChartPlan>,
    pub shared_histogram_bytes: u64,
    pub shared_density_bytes: u64,
    pub shared_domain_bytes: u64,
    pub additional_peak_bytes: u64,
    pub referenced_bytes: u64,
}

impl LinkedChartResources {
    fn charge(&mut self, view: HistogramChartPlan) {
        self.shared_histogram_bytes = self.shared_histogram_bytes.max(view.shared_histogram_bytes);
        self.shared_density_bytes = self.shared_density_bytes.max(view.shared_density_bytes);
        self.shared_domain_bytes = self.shared_domain_bytes.max(view.shared_domain_bytes);
        self.additional_peak_bytes += view.additional_peak_bytes;
        self.referenced_bytes = self.shared_histogram_bytes
            + self.shared_density_bytes
            + self.shared_domain_bytes
            + self.additional_peak_bytes;
    }
}

/// A submitted replacement. GPU completion and inspection remain explicit.
/// The temporary peak counts both attachments, including their color targets.
/// Shared producer allocations are counted at most once; these are logical
/// payloads, without allocator overhead or deferred GPU reclamation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct LinkedChartReplacement {
    pub previous_revision: HistogramChartRevision,
    pub revision: HistogramChartRevision,
    pub before: LinkedChartResources,
    pub after: LinkedChartResources,
    pub peak_additional_bytes: u64,
    pub peak_referenced_bytes: u64,
    pub settings_upload_bytes: u64,
    pub selector_upload_bytes: u64,
    pub submissions: u64,
    pub compute_dispatches: u64,
    pub draws: u64,
    pub automatic_readback_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct HistogramChartActivity {
    pub revision: Option<HistogramChartRevision>,
    pub updates: u64,
    pub dispatches: u64,
    pub draws: u64,
    /// Attachment to an already drawn producer submits one initial draw.
    /// Later refreshes share the producer's submission.
    pub additional_submissions: u64,
    pub inspection_bytes: u64,
    /// Completed explicit RGBA exports, separate from bin inspection.
    pub exports: u64,
    pub export_bytes: u64,
    /// Includes row alignment in the mapped GPU staging buffer.
    pub export_staging_bytes: u64,
    pub selector_upload_bytes: u64,
}

/// Explicit snapshot of the consumer. Guarded and empty draws suppress marks.
/// The marks are projected F32 rows, including the projection status lane.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct HistogramChartInspection {
    pub revision: HistogramChartRevision,
    pub guard: u32,
    pub plotted: u32,
    pub start_bin: u32,
    pub marks: Vec<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density_line: Option<DensityLine>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<[u32; 2]>,
    pub readback_bytes: u64,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Settings {
    viewport: [f32; 4],
    rotation: [f32; 4],
    palette: [[f32; 4]; 8],
    grid: [u32; 4],
}

struct Pass {
    pipeline: wgpu::ComputePipeline,
    bindings: wgpu::BindGroup,
    groups: u32,
}

impl Pass {
    fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        entry: &str,
        buffers: &[(u32, &wgpu::Buffer)],
        groups: u32,
    ) -> Self {
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: None,
            module: shader,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            cache: None,
        });
        let bindings = bind(device, &pipeline.get_bind_group_layout(0), entry, buffers);
        Self {
            pipeline,
            bindings,
            groups,
        }
    }

    fn encode(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.dispatch_workgroups(self.groups, 1, 1);
    }
}

fn bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    label: &str,
    buffers: &[(u32, &wgpu::Buffer)],
) -> wgpu::BindGroup {
    let entries = buffers
        .iter()
        .map(|&(binding, buffer)| wgpu::BindGroupEntry {
            binding,
            resource: buffer.as_entire_binding(),
        })
        .collect::<Vec<_>>();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &entries,
    })
}

struct LineState {
    selector: wgpu::Buffer,
    value: Mutex<DensityLine>,
}

// Native wgpu-core captures synchronous resource and submit validation in
// thread-local scopes; its pop returns a ready future. Poll each scope once
// so an unsupported backend fails closed without waiting for submitted work.
// The browser's separate WebGPU host owns its asynchronous error scopes.
#[cfg(not(target_arch = "wasm32"))]
fn checked_candidate<T>(
    device: &wgpu::Device,
    operation: impl FnOnce() -> VizResult<T>,
) -> VizResult<T> {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};
    use wgpu::ErrorFilter::{Internal, OutOfMemory, Validation};

    let scopes = [Internal, OutOfMemory, Validation].map(|filter| device.push_error_scope(filter));
    let result = operation();
    let mut scope_error = None;
    let mut context = Context::from_waker(Waker::noop());
    for scope in scopes.into_iter().rev() {
        let fault = match std::pin::pin!(scope.pop()).poll(&mut context) {
            Poll::Ready(None) => None,
            Poll::Ready(Some(fault)) => Some(error(format!(
                "could not submit linked chart candidate: {fault}"
            ))),
            Poll::Pending => Some(error(
                "linked chart candidate requires synchronous native GPU validation",
            )),
        };
        scope_error = scope_error.or(fault);
    }
    let candidate = result?;
    if let Some(fault) = scope_error {
        return Err(fault);
    }
    Ok(candidate)
}

#[cfg(target_arch = "wasm32")]
fn checked_candidate<T>(
    _: &wgpu::Device,
    operation: impl FnOnce() -> VizResult<T>,
) -> VizResult<T> {
    operation()
}

pub(super) struct Consumer {
    attachment: u64,
    chart_id: String,
    plan: HistogramChartPlan,
    activity: Mutex<HistogramChartActivity>,
    target: ColorTarget,
    view: wgpu::TextureView,
    packed: wgpu::Buffer,
    line: Option<LineState>,
    marks: wgpu::Buffer,
    domain: wgpu::Buffer,
    pack: Pass,
    project: Pass,
    guard: Pass,
    draw: wgpu::RenderPipeline,
    draw_group: wgpu::BindGroup,
}

impl Consumer {
    fn new(
        device: &wgpu::Device,
        source: &Producer,
        attachment: u64,
        bins_buffer: &wgpu::Buffer,
        chart: &HistogramChart,
        line: Option<DensityLine>,
        [width, height]: [u32; 2],
    ) -> VizResult<Self> {
        let bins = chart.bins();
        let limits = device.limits();
        let packed_bytes = chart.packed_bytes();
        let marks_bytes = chart.marks_bytes();
        let domain_bytes = chart.domain_bytes();
        let groups = chart.project_workgroups();
        if !chart.matches_producer(&source.plan, source.counted)
            || bins_buffer.size() != chart.source_bytes()
            || chart.density_line().is_some() != line.is_some()
            || source.domain.size() < 32
            || source.domain.size() > limits.max_storage_buffer_binding_size
            || packed_bytes != u64::from(bins) * 16
            || marks_bytes != u64::from(bins) * 16
            || domain_bytes != 32
        {
            return Err(error(
                "histogram chart does not match the checked resident producer",
            ));
        }
        if !(128..=limits.max_texture_dimension_2d).contains(&width)
            || !(128..=limits.max_texture_dimension_2d).contains(&height)
            || packed_bytes.max(marks_bytes)
                > limits
                    .max_buffer_size
                    .min(limits.max_storage_buffer_binding_size)
            || limits.max_storage_buffers_per_shader_stage < 4
            || limits.max_compute_workgroup_size_x < 128
            || limits.max_compute_invocations_per_workgroup < 128
            || groups > limits.max_compute_workgroups_per_dimension
        {
            return Err(error(
                "histogram chart exceeds device limits or has an invalid viewport",
            ));
        }
        let storage = |label, size, inspect| {
            let mut usage = wgpu::BufferUsages::STORAGE;
            if inspect {
                usage |= wgpu::BufferUsages::COPY_SRC;
            }
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let packed = storage("histogram chart table", packed_bytes, true);
        let line = line
            .map(|value| -> VizResult<_> {
                let selector = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("density line selector"),
                    contents: bytemuck::bytes_of(&value.selector()?),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });
                Ok(LineState {
                    selector,
                    value: Mutex::new(value),
                })
            })
            .transpose()?;
        let marks = storage("histogram chart marks", marks_bytes, true);
        let domain = storage("histogram chart domain", domain_bytes, true);
        let shader = |label, code: &str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(code.into()),
            })
        };
        let transport = shader("histogram chart transport", chart.transport_wgsl());
        let projection = shader("checked histogram chart projection", &chart.kernel().wgsl);
        let trace = shader("histogram chart trace", chart.trace_wgsl());
        let mut pack_bindings = vec![(0, bins_buffer), (1, &packed)];
        let mut guard_bindings = vec![
            (0, bins_buffer),
            (2, &marks),
            (3, &source.domain),
            (4, &domain),
        ];
        if let Some(line) = &line {
            pack_bindings.push((HistogramChart::DENSITY_SELECTOR_BINDING, &line.selector));
            guard_bindings.push((HistogramChart::DENSITY_SELECTOR_BINDING, &line.selector));
        }
        let pack = Pass::new(
            device,
            &transport,
            HistogramChart::PACK_ENTRY,
            &pack_bindings,
            1,
        );
        let project = Pass::new(
            device,
            &projection,
            "main",
            &[(0, &packed), (1, &marks)],
            groups,
        );
        let guard = Pass::new(
            device,
            &transport,
            HistogramChart::GUARD_ENTRY,
            &guard_bindings,
            1,
        );
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let draw = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("checked histogram chart draw"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &trace,
                entry_point: Some(HistogramChart::TRACE_VERTEX),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &trace,
                entry_point: Some(HistogramChart::TRACE_FRAGMENT),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let mut palette = [[0.0; 4]; 8];
        palette[0] = [0.125, 0.176, 0.522, 1.0];
        let settings = Settings {
            viewport: [width as f32, height as f32, 1.0, 0.0],
            rotation: [1.0, 0.0, 1.0, 0.0],
            palette,
            grid: [bins, 2, 0, 0],
        };
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("histogram chart view settings"),
            contents: bytemuck::bytes_of(&settings),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let draw_group = bind(
            device,
            &draw.get_bind_group_layout(0),
            "histogram chart draw bindings",
            &[(0, &marks), (1, &domain), (2, &uniform)],
        );
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("histogram chart target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = color.create_view(&Default::default());
        let color_bytes = u64::from(width) * u64::from(height) * 4;
        let settings_bytes = uniform.size();
        let selector_bytes = line.as_ref().map_or(0, |line| line.selector.size());
        let plan = HistogramChartPlan {
            bins,
            size: [width, height],
            shared_histogram_bytes: if line.is_none() {
                bins_buffer.size()
            } else {
                0
            },
            shared_density_bytes: if line.is_some() {
                bins_buffer.size()
            } else {
                0
            },
            selector_bytes,
            shared_domain_bytes: source.domain.size(),
            packed_bytes,
            marks_bytes,
            domain_bytes,
            settings_bytes,
            color_bytes,
            additional_peak_bytes: packed_bytes
                + marks_bytes
                + domain_bytes
                + settings_bytes
                + selector_bytes
                + color_bytes,
            initial_upload_bytes: std::mem::size_of::<Settings>() as u64 + selector_bytes,
            update_upload_bytes: 0,
            automatic_readback_bytes: 0,
        };
        Ok(Self {
            attachment,
            chart_id: chart.id().into(),
            plan,
            activity: Mutex::default(),
            target: ColorTarget { color },
            view,
            packed,
            line,
            marks,
            domain,
            pack,
            project,
            guard,
            draw,
            draw_group,
        })
    }

    pub(super) fn encode(&self, encoder: &mut wgpu::CommandEncoder) {
        self.pack.encode(encoder);
        self.project.encode(encoder);
        self.guard.encode(encoder);
        let mut draw = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("draw checked histogram chart"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.970,
                        g: 0.965,
                        b: 0.945,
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
        draw.set_pipeline(&self.draw);
        draw.set_bind_group(0, &self.draw_group, &[]);
        draw.draw(0..self.plan.bins * 6, 0..1);
    }

    pub(super) fn submitted(&self, frame: HistogramChartRevision, moved: bool) {
        let mut activity = self.activity.lock().expect("histogram chart activity");
        let line = activity.revision.map_or(0, |r| r.line) + u64::from(moved);
        activity.revision = Some(HistogramChartRevision {
            attachment: self.attachment,
            line,
            ..frame
        });
        if moved {
            activity.additional_submissions += 1;
            activity.selector_upload_bytes += DensityLine::SELECTOR_BYTES;
        }
        activity.updates += 1;
        activity.dispatches += 3;
        activity.draws += 1;
    }
}

impl LinkedSurface {
    pub fn histogram_charts(&self) -> LinkedChartResources {
        let mut result = LinkedChartResources {
            primary: self.histogram_chart_plan_at(LinkedChartSlot::Primary),
            secondary: self.histogram_chart_plan_at(LinkedChartSlot::Secondary),
            ..Default::default()
        };
        for view in [result.primary, result.secondary].into_iter().flatten() {
            // Each nonzero shared component names one fixed producer buffer.
            result.charge(view);
        }
        result
    }

    pub fn histogram_chart_id(&self) -> Option<&str> {
        self.histogram_chart_id_at(LinkedChartSlot::Primary)
    }

    pub fn histogram_chart_id_at(&self, slot: LinkedChartSlot) -> Option<&str> {
        self.consumers[slot as usize]
            .as_ref()
            .map(|c| c.chart_id.as_str())
    }

    pub fn histogram_chart_plan(&self) -> Option<HistogramChartPlan> {
        self.histogram_chart_plan_at(LinkedChartSlot::Primary)
    }

    pub fn histogram_chart_plan_at(&self, slot: LinkedChartSlot) -> Option<HistogramChartPlan> {
        self.consumers[slot as usize].as_ref().map(|c| c.plan)
    }

    /// Sample the last submitted chart from the same device without a readback.
    /// Before the first producer frame, there is no rendered texture to present.
    pub fn histogram_chart_texture(&self) -> Option<&wgpu::Texture> {
        self.histogram_chart_texture_at(LinkedChartSlot::Primary)
    }

    pub fn histogram_chart_texture_at(&self, slot: LinkedChartSlot) -> Option<&wgpu::Texture> {
        let consumer = self.consumers[slot as usize].as_ref()?;
        consumer.activity.lock().ok()?.revision?;
        Some(&consumer.target.color)
    }

    pub fn histogram_chart_activity(&self) -> Option<HistogramChartActivity> {
        self.histogram_chart_activity_at(LinkedChartSlot::Primary)
    }

    pub fn histogram_chart_activity_at(
        &self,
        slot: LinkedChartSlot,
    ) -> Option<HistogramChartActivity> {
        let consumer = self.consumers[slot as usize].as_ref()?;
        Some(*consumer.activity.lock().ok()?)
    }
}

impl Runtime {
    /// Attach a checked consumer to a linked surface formed from an admitted
    /// projection. An already published histogram is rendered immediately.
    pub fn attach_histogram_chart(
        &self,
        surface: &mut LinkedSurface,
        chart: &HistogramChart,
        size: [u32; 2],
    ) -> VizResult<()> {
        self.attach_histogram_chart_at(surface, LinkedChartSlot::Primary, chart, size)
    }

    pub fn attach_histogram_chart_at(
        &self,
        surface: &mut LinkedSurface,
        slot: LinkedChartSlot,
        chart: &HistogramChart,
        size: [u32; 2],
    ) -> VizResult<()> {
        self.attach_chart_port(surface, slot, chart, None, size)
    }

    /// Replace a rendered histogram consumer only if the edited slot is
    /// still at the observed revision. The existing attachment remains
    /// active if the revision, producer seal or viewport is refused.
    ///
    /// Success submits the new consumer once using the existing buffers.
    /// The device guard can suppress invalid marks in the new attachment.
    /// Inspect its guard explicitly to distinguish suppression from empty output.
    /// Queue completion and inspection remain explicit operations.
    pub fn replace_histogram_chart_at(
        &self,
        surface: &mut LinkedSurface,
        slot: LinkedChartSlot,
        expected: HistogramChartRevision,
        chart: &HistogramChart,
        size: [u32; 2],
    ) -> VizResult<()> {
        self.validate_replacement(surface, slot, expected)?;
        if surface.consumers[slot as usize]
            .as_ref()
            .is_some_and(|consumer| consumer.line.is_some())
        {
            return Err(error(
                "histogram chart replacement requires a histogram slot",
            ));
        }
        self.replace_chart_port(surface, slot, expected, chart, None, size)?;
        Ok(())
    }

    /// Replace one rendered consumer with a checked histogram or density-line
    /// attachment. Use a density-line recipe with a selector, or a histogram
    /// recipe with no selector. The exact previous slot revision is required.
    ///
    /// The exclusive surface borrow prevents concurrent native edits during
    /// submission. A refused recipe, selector, owner, viewport or native
    /// GPU validation result leaves the current output installed. Successful submission can still produce
    /// shader-guarded empty output; inspect it explicitly if needed.
    pub fn replace_linked_chart_at(
        &self,
        surface: &mut LinkedSurface,
        slot: LinkedChartSlot,
        expected: HistogramChartRevision,
        chart: &HistogramChart,
        line: Option<DensityLine>,
        size: [u32; 2],
    ) -> VizResult<LinkedChartReplacement> {
        self.validate_replacement(surface, slot, expected)?;
        self.replace_chart_port(surface, slot, expected, chart, line, size)
    }

    fn validate_replacement(
        &self,
        surface: &LinkedSurface,
        slot: LinkedChartSlot,
        expected: HistogramChartRevision,
    ) -> VizResult<()> {
        self.validate_linked_owner(surface)?;
        let frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        let current = surface
            .histogram_chart_activity_at(slot)
            .and_then(|activity| activity.revision);
        if current != Some(expected)
            || expected.histogram != frame.histogram
            || expected.range != frame.range
            || expected.density != frame.density
        {
            return Err(error(
                "histogram chart replacement requires the current rendered slot revision",
            ));
        }
        Ok(())
    }

    fn replace_chart_port(
        &self,
        surface: &mut LinkedSurface,
        slot: LinkedChartSlot,
        expected: HistogramChartRevision,
        chart: &HistogramChart,
        line: Option<DensityLine>,
        size: [u32; 2],
    ) -> VizResult<LinkedChartReplacement> {
        let before = surface.histogram_charts();
        self.attach_chart_port(surface, slot, chart, line, size)?;
        let after = surface.histogram_charts();
        let plan = surface
            .histogram_chart_plan_at(slot)
            .expect("published replacement");
        let activity = surface
            .histogram_chart_activity_at(slot)
            .expect("published replacement");
        let mut overlap = before;
        overlap.charge(plan);
        Ok(LinkedChartReplacement {
            previous_revision: expected,
            revision: activity
                .revision
                .expect("replacement of a rendered attachment"),
            before,
            after,
            peak_additional_bytes: overlap.additional_peak_bytes,
            peak_referenced_bytes: overlap.referenced_bytes,
            settings_upload_bytes: plan.settings_bytes,
            selector_upload_bytes: plan.selector_bytes,
            submissions: activity.additional_submissions,
            compute_dispatches: activity.dispatches,
            draws: activity.draws,
            automatic_readback_bytes: plan.automatic_readback_bytes,
        })
    }

    pub fn attach_density_line_chart(
        &self,
        surface: &mut LinkedSurface,
        chart: &HistogramChart,
        line: DensityLine,
        size: [u32; 2],
    ) -> VizResult<()> {
        self.attach_density_line_chart_at(surface, LinkedChartSlot::Primary, chart, line, size)
    }

    pub fn attach_density_line_chart_at(
        &self,
        surface: &mut LinkedSurface,
        slot: LinkedChartSlot,
        chart: &HistogramChart,
        line: DensityLine,
        size: [u32; 2],
    ) -> VizResult<()> {
        self.attach_chart_port(surface, slot, chart, Some(line), size)
    }

    fn attach_chart_port(
        &self,
        surface: &mut LinkedSurface,
        slot: LinkedChartSlot,
        chart: &HistogramChart,
        line: Option<DensityLine>,
        size: [u32; 2],
    ) -> VizResult<()> {
        self.validate_linked_owner(surface)?;
        let source = surface.consumer_source.as_ref().ok_or_else(|| {
            error("histogram chart requires a surface built from an admitted checked projection")
        })?;
        let frame = surface
            .frame
            .get_mut()
            .map_err(|_| error("linked frame unavailable"))?;
        let attachment = frame
            .attachment
            .checked_add(1)
            .ok_or_else(|| error("linked chart attachment revision exhausted"))?;
        let counters = if let Some(selector) = line {
            selector.selector()?;
            let density = surface
                .density
                .as_ref()
                .ok_or_else(|| error("density line chart requires projection density"))?;
            if !chart
                .density_line()
                .is_some_and(|port| port.matches_density(&density.recipe))
            {
                return Err(error(
                    "density line chart does not match the checked density producer",
                ));
            }
            if frame.histogram != 0 && frame.density == 0 {
                return Err(error("density line needs a submitted density frame"));
            }
            &density.buffer
        } else {
            &surface.counters
        };
        let device = self.device_handle();
        let consumer = checked_candidate(device, || {
            let consumer = Consumer::new(device, source, attachment, counters, chart, line, size)?;
            if frame.histogram > 0 {
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("initialize histogram chart"),
                });
                consumer.encode(&mut encoder);
                self.queue_handle().submit(Some(encoder.finish()));
            }
            Ok(consumer)
        })?;
        if frame.histogram > 0 {
            consumer.submitted(*frame, false);
            consumer
                .activity
                .lock()
                .expect("histogram chart activity")
                .additional_submissions += 1;
        }
        frame.attachment = attachment;
        surface.consumers[slot as usize] = Some(consumer);
        Ok(())
    }

    /// Move the fixed projection coordinate. Only the attached chart is submitted.
    pub fn set_density_line_chart(
        &self,
        surface: &LinkedSurface,
        line: DensityLine,
    ) -> VizResult<()> {
        self.set_density_line_chart_at(surface, LinkedChartSlot::Primary, line)
    }

    pub fn set_density_line_chart_at(
        &self,
        surface: &LinkedSurface,
        slot: LinkedChartSlot,
        line: DensityLine,
    ) -> VizResult<()> {
        self.validate_linked_owner(surface)?;
        let selector = line.selector()?;
        let frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        if frame.density == 0 {
            return Err(error("density line needs a submitted density frame"));
        }
        let consumer = surface.consumers[slot as usize]
            .as_ref()
            .ok_or_else(|| error("no linked chart is attached"))?;
        let state = consumer
            .line
            .as_ref()
            .ok_or_else(|| error("attached chart has no density selector"))?;
        let mut value = state.value.lock().expect("density line selection");
        if *value == line {
            return Ok(());
        }
        let mut encoder =
            self.device_handle()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("move density line chart"),
                });
        self.queue_handle()
            .write_buffer(&state.selector, 0, bytemuck::bytes_of(&selector));
        consumer.encode(&mut encoder);
        self.queue_handle().submit(Some(encoder.finish()));
        *value = line;
        consumer.submitted(*frame, true);
        Ok(())
    }

    pub fn detach_histogram_chart(&self, surface: &mut LinkedSurface) -> VizResult<()> {
        self.detach_histogram_chart_at(surface, LinkedChartSlot::Primary)
    }

    pub fn detach_histogram_chart_at(
        &self,
        surface: &mut LinkedSurface,
        slot: LinkedChartSlot,
    ) -> VizResult<()> {
        self.validate_linked_owner(surface)?;
        surface.consumers[slot as usize] = None;
        Ok(())
    }

    /// Read the domain and one bin or the complete mark table on demand.
    /// The same submission copies both parts, and the frame lock pins its revision.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_histogram_chart(
        &self,
        surface: &LinkedSurface,
        expected: Option<HistogramChartRevision>,
        bin: Option<u32>,
    ) -> VizResult<HistogramChartInspection> {
        self.inspect_histogram_chart_at(surface, LinkedChartSlot::Primary, expected, bin)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_histogram_chart_at(
        &self,
        surface: &LinkedSurface,
        slot: LinkedChartSlot,
        expected: Option<HistogramChartRevision>,
        bin: Option<u32>,
    ) -> VizResult<HistogramChartInspection> {
        self.inspect_chart(surface, slot, expected, bin, false)
    }

    /// Read one projected slot and its two exact cell/bin counts explicitly.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_histogram_chart_counts(
        &self,
        surface: &LinkedSurface,
        expected: Option<HistogramChartRevision>,
        bin: u32,
    ) -> VizResult<HistogramChartInspection> {
        self.inspect_histogram_chart_counts_at(surface, LinkedChartSlot::Primary, expected, bin)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn inspect_histogram_chart_counts_at(
        &self,
        surface: &LinkedSurface,
        slot: LinkedChartSlot,
        expected: Option<HistogramChartRevision>,
        bin: u32,
    ) -> VizResult<HistogramChartInspection> {
        self.inspect_chart(surface, slot, expected, Some(bin), true)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn inspect_chart(
        &self,
        surface: &LinkedSurface,
        slot: LinkedChartSlot,
        expected: Option<HistogramChartRevision>,
        bin: Option<u32>,
        counts: bool,
    ) -> VizResult<HistogramChartInspection> {
        self.validate_linked_owner(surface)?;
        let frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        let consumer = surface.consumers[slot as usize]
            .as_ref()
            .ok_or_else(|| error("no histogram chart is attached"))?;
        // Keep the surface lock until the read is complete. An edit or
        // selector movement in the other slot does not stale this receipt.
        let revision = consumer
            .activity
            .lock()
            .expect("histogram chart activity")
            .revision
            .filter(|r| r.histogram == frame.histogram && expected.is_none_or(|want| want == *r))
            .ok_or_else(|| {
                error("histogram chart inspection requires the current rendered revision")
            })?;
        let (start_bin, rows) = if let Some(bin) = bin {
            if bin >= consumer.plan.bins {
                return Err(error("histogram chart bin is out of range"));
            }
            (bin, 1)
        } else {
            (0, consumer.plan.bins)
        };
        let mut components = vec![
            (&consumer.domain, 12, 1),
            (&consumer.domain, 28, 1),
            (
                &consumer.marks,
                u64::from(start_bin) * 16,
                rows as usize * 4,
            ),
        ];
        if counts {
            components.push((&consumer.packed, u64::from(start_bin) * 16 + 8, 2));
        }
        let density_line = consumer
            .line
            .as_ref()
            .map(|line| *line.value.lock().expect("density line selection"));
        let result = self.read_buffer_ranges(components.into_iter(), |words| {
            let guard = f32::from_bits(words[1]) as u32;
            let plotted = f32::from_bits(words[0]) as u32;
            HistogramChartInspection {
                revision,
                guard,
                plotted,
                start_bin,
                density_line,
                counts: (guard == 0 && counts).then(|| {
                    words[6..8]
                        .try_into()
                        .map(|row: [u32; 2]| row.map(|v| f32::from_bits(v) as u32))
                        .expect("two packed counts")
                }),
                marks: if guard == 0 && plotted > 0 {
                    words[2..2 + rows as usize * 4]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|row| row.map(f32::from_bits))
                        .collect()
                } else {
                    Vec::new()
                },
                readback_bytes: words.len() as u64 * 4,
            }
        })?;
        consumer
            .activity
            .lock()
            .expect("histogram chart activity")
            .inspection_bytes += result.readback_bytes;
        Ok(result)
    }

    /// Explicit final-pixel export for the attached chart.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_histogram_chart_rgba(&self, surface: &LinkedSurface) -> VizResult<Vec<u8>> {
        self.read_histogram_chart_rgba_at(surface, LinkedChartSlot::Primary)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_histogram_chart_rgba_at(
        &self,
        surface: &LinkedSurface,
        slot: LinkedChartSlot,
    ) -> VizResult<Vec<u8>> {
        self.validate_linked_owner(surface)?;
        let frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        if frame.histogram == 0 {
            return Err(error("histogram chart has no rendered frame"));
        }
        let consumer = surface.consumers[slot as usize]
            .as_ref()
            .ok_or_else(|| error("no histogram chart is attached"))?;
        let color = &consumer.target.color;
        let pixels = self.read_texture_rgba(color)?;
        let alignment = u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let padded = (u64::from(color.width()) * 4).div_ceil(alignment) * alignment;
        let mut activity = consumer.activity.lock().expect("histogram chart activity");
        activity.exports += 1;
        activity.export_bytes += pixels.len() as u64;
        activity.export_staging_bytes += padded * u64::from(color.height());
        Ok(pixels)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires native WebGPU"]
    fn candidate_validation_catches_device_errors_without_waiting_for_queue() {
        let runtime = pollster::block_on(Runtime::new()).unwrap();
        let device = runtime.device_handle();
        let error = checked_candidate(device, || {
            Ok(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("intentionally invalid consumer staging buffer"),
                size: 16,
                usage: wgpu::BufferUsages::empty(),
                mapped_at_creation: false,
            }))
        })
        .unwrap_err();
        assert!(
            error
                .message
                .contains("could not submit linked chart candidate")
        );
        let recovered = checked_candidate(device, || Ok(1)).unwrap();
        assert_eq!(recovered, 1);
    }
}
