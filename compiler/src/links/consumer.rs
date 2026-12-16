//! Checked device-owned linked histogram consumer. A producer plan identifies
//! the logical port; hosts must also bind the actual live producer resources.
use super::{Axis, LinkedDensityRecipe, LinkedViews, standard_distribution};
use crate::*;
use serde_json::Value;

/// A fixed coordinate in the normalized, bottom-up 32 × 32 projection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DensityLine {
    Row(u32),
    Column(u32),
}

impl DensityLine {
    pub const SIDE: u32 = 32;
    pub const SELECTOR_BYTES: u64 = 4;

    pub fn selector(self) -> VizResult<u32> {
        let (index, column) = match self {
            Self::Row(index) => (index, false),
            Self::Column(index) => (index, true),
        };
        if index >= Self::SIDE {
            return Err(invalid("density row or column is outside 0 through 31"));
        }
        Ok(index + if column { Self::SIDE } else { 0 })
    }

    /// Fixed half-open strip in normalized coordinates, with 1 included in the final strip.
    pub fn interval(self) -> VizResult<[f32; 2]> {
        let index = self.selector()? % Self::SIDE;
        Ok([index as f32 / 32.0, (index + 1) as f32 / 32.0])
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DensityLinePort {
    pub abi: &'static str,
    pub shader_hash: String,
    pub side: u32,
    pub bytes: u64,
    pub status_offset: u64,
    pub all_offset: u64,
    pub selected_offset: u64,
    pub selector_bytes: u64,
    pub selection_definition_id: &'static str,
}

impl DensityLinePort {
    pub const ABI: &'static str = "viz-lang:linked-density-line@1";

    fn from_recipe(recipe: LinkedDensityRecipe) -> Self {
        Self {
            abi: Self::ABI,
            shader_hash: recipe.shader_hash,
            side: recipe.side,
            bytes: recipe.bytes,
            status_offset: recipe.status_offset,
            all_offset: recipe.all_offset,
            selected_offset: recipe.selected_offset,
            selector_bytes: DensityLine::SELECTOR_BYTES,
            selection_definition_id: recipe.selection_definition_id,
        }
    }

    pub fn matches_density(&self, recipe: &LinkedDensityRecipe) -> bool {
        self.shader_hash == recipe.shader_hash
            && self.side == recipe.side
            && self.bytes == recipe.bytes
            && self.status_offset == recipe.status_offset
            && self.all_offset == recipe.all_offset
            && self.selected_offset == recipe.selected_offset
            && self.selection_definition_id == recipe.selection_definition_id
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    abi: &'static str,
    id: String,
    chart: String,
    definition: String,
    checker: String,
    axes: [String; 3],
    title: String,
    series: String,
    bins: u32,
    axis: Axis,
    projection_axes: [Axis; 2],
    producer_kernel: String,
    producer_histogram_hash: String,
    producer_rows: usize,
    producer_counted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    density_line: Option<DensityLinePort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    port: Option<&'static str>,
    bin_definition_id: String,
    consumer_kernel: String,
    transport_shader_hash: String,
    trace_shader_hash: String,
    project_workgroups: u32,
    render_vertices: u32,
    packed_bytes: u64,
    marks_bytes: u64,
    domain_bytes: u64,
    storage_bytes: u64,
    automatic_readback_bytes: u64,
    upload_bytes: u64,
}

/// Sealed recipe for one checked projection and the exact raw linked
/// histogram port that feeds it. Serialization is an inspection projection.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistogramChart {
    #[serde(flatten)]
    metadata: Metadata,
    kernel: GpuKernel,
    transport_wgsl: String,
    trace_wgsl: &'static str,
}

impl HistogramChart {
    pub const ABI: &'static str = "viz-lang:linked-histogram-chart@1";
    pub const PACK_ENTRY: &'static str = "pack_histogram";
    pub const GUARD_ENTRY: &'static str = "guard_histogram";
    pub const DENSITY_SELECTOR_BINDING: u32 = 5;
    pub const TRACE_VERTEX: &'static str = "surface";
    pub const TRACE_FRAGMENT: &'static str = "pigment";
    pub const PACK_BINDINGS: &'static [(u32, &'static str)] = &[(0, "counters"), (1, "packed")];
    pub const GUARD_BINDINGS: &'static [(u32, &'static str)] = &[
        (0, "counters"),
        (2, "marks"),
        (3, "producerDomain"),
        (4, "domain"),
    ];

    pub fn compile(
        producer: &DevicePlan,
        counted: bool,
        program: &Program,
        name: &str,
    ) -> VizResult<Self> {
        Self::compile_port(producer, counted, program, name, None)
    }

    pub fn compile_density_line(
        producer: &DevicePlan,
        counted: bool,
        program: &Program,
        name: &str,
    ) -> VizResult<Self> {
        let recipe = producer
            .linked_program
            .as_ref()
            .and_then(|linked| linked.density_recipe(counted))
            .ok_or_else(|| invalid("density line requires the checked linked density port"))?;
        Self::compile_port(
            producer,
            counted,
            program,
            name,
            Some(DensityLinePort::from_recipe(recipe)),
        )
    }

    fn compile_port(
        producer: &DevicePlan,
        counted: bool,
        program: &Program,
        name: &str,
        density_line: Option<DensityLinePort>,
    ) -> VizResult<Self> {
        let (links, histogram_hash) = producer_port(producer, counted)?;
        let bins = density_line
            .as_ref()
            .map_or(links.bins, |density| density.side);
        let program = stdlib::closure(program, name)?;
        let def = &program[name];
        let Body::Chart(plot) = &def.body else {
            return Err(invalid("expected a checked chart").at(name));
        };
        if !plot.gpu
            || plot.kind != Kind::Scatter
            || plot.missing != Missing::Reject
            || plot.marks.len() != 1
            || plot.marks[0].coordinates.len() != 2
            || plot.links.is_some()
            || plot.summary.is_some()
            || plot.sampling.is_some()
            || plot.facet.is_some()
            || plot.uncertainty.is_some()
            || def.params.len() != 4
            || def
                .params
                .iter()
                .zip(["bin", "bins", "total", "selected"])
                .any(|(p, column)| p.name != column || p.ty != Type::F64)
        {
            return Err(invalid("expected one resident GPU scatter with missing reject and f64 columns bin, bins, total, selected in order").at(name));
        }
        let report = verify(&program)?;
        let kernel = gpu_kernel(&program, &report.facts, name)?;
        if kernel.stage != Stage::Project
            || kernel.precision != Precision::F32
            || kernel.columns != 4
            || kernel.marks != 1
            || kernel.linked_program.is_some()
            || kernel.abi().max_rows < bins as usize
        {
            return Err(invalid("target has an incompatible checked Project ABI").at(name));
        }
        if !kernel.obligations.is_empty() {
            return Err(
                invalid("histogram projection cannot require an external proof receipt").at(name),
            );
        }
        let bytes = 16 * u64::from(bins);
        let storage = 2 * bytes + 32;
        let workgroups = (bins as usize).div_ceil(kernel.workgroup);
        check_performance(def, &kernel, bins, workgroups, storage)?;

        let transport = match &density_line {
            Some(port) => include_str!("density_line_consumer.wgsl")
                .replace("/*WORDS*/", &(port.bytes / 4).to_string())
                .replace("/*STATUS*/", &(port.status_offset / 4).to_string())
                .replace("/*ALL*/", &(port.all_offset / 4).to_string())
                .replace("/*SELECTED*/", &(port.selected_offset / 4).to_string()),
            None => include_str!("histogram_consumer.wgsl").into(),
        };
        let transport_wgsl = (transport + include_str!("consumer_domain.wgsl"))
            .replace("/*BINS*/", &bins.to_string())
            .replace("/*CAP*/", &producer.rows.to_string());
        let trace_wgsl = crate::mesh::TRACE_WGSL;
        #[cfg(not(target_arch = "wasm32"))]
        {
            webgpu::validate_wgsl(&kernel)?;
            crate::mesh::validate_render_shader(&transport_wgsl)?;
            crate::mesh::validate_render_shader(trace_wgsl)?;
        }
        let standard = standard_distribution()?;
        let transport_hash = hash(&transport_wgsl);
        let trace_hash = hash(&trace_wgsl);
        let id = hash(&(
            Self::ABI,
            CHECKER.as_str(),
            (
                &producer.kernel,
                producer.rows,
                counted,
                links,
                &histogram_hash,
                &standard.bin_id,
            ),
            (&kernel.id, &kernel.chart_id, &transport_hash, &trace_hash),
        ));
        let id = density_line
            .as_ref()
            .map_or_else(|| id.clone(), |port| hash(&(&id, port)));
        Ok(Self {
            metadata: Metadata {
                abi: Self::ABI,
                id,
                chart: name.to_owned(),
                definition: kernel.chart_id.clone(),
                checker: CHECKER.clone(),
                axes: plot.axis_labels(),
                title: plot.title.clone(),
                series: plot.marks[0].name.clone(),
                bins,
                axis: links.histogram,
                projection_axes: links.projection,
                producer_kernel: producer.kernel.clone(),
                producer_histogram_hash: histogram_hash,
                producer_rows: producer.rows,
                producer_counted: counted,
                port: density_line.as_ref().map(|_| "density-line"),
                density_line,
                bin_definition_id: standard.bin_id.clone(),
                consumer_kernel: kernel.id.clone(),
                transport_shader_hash: transport_hash,
                trace_shader_hash: trace_hash,
                project_workgroups: workgroups as u32,
                render_vertices: bins * 6,
                packed_bytes: bytes,
                marks_bytes: bytes,
                domain_bytes: 32,
                storage_bytes: storage,
                automatic_readback_bytes: 0,
                upload_bytes: 0,
            },
            kernel,
            transport_wgsl,
            trace_wgsl,
        })
    }

    /// Identity and resource metadata without complete shader sources.
    pub fn description(&self) -> Value {
        serde_json::json!(self.metadata)
    }
    pub fn id(&self) -> &str {
        &self.metadata.id
    }
    pub fn bins(&self) -> u32 {
        self.metadata.bins
    }
    pub fn axis(&self) -> Axis {
        self.metadata.axis
    }
    pub fn producer_kernel(&self) -> &str {
        &self.metadata.producer_kernel
    }
    pub fn producer_counted(&self) -> bool {
        self.metadata.producer_counted
    }
    pub fn density_line(&self) -> Option<&DensityLinePort> {
        self.metadata.density_line.as_ref()
    }

    pub fn source_bytes(&self) -> u64 {
        self.density_line()
            .map_or(u64::from(4 + 2 * self.bins()) * 4, |port| port.bytes)
    }

    pub fn kernel(&self) -> &GpuKernel {
        &self.kernel
    }
    pub fn transport_wgsl(&self) -> &str {
        &self.transport_wgsl
    }
    pub fn trace_wgsl(&self) -> &str {
        self.trace_wgsl
    }
    pub fn packed_bytes(&self) -> u64 {
        self.metadata.packed_bytes
    }
    pub fn marks_bytes(&self) -> u64 {
        self.metadata.marks_bytes
    }
    pub fn domain_bytes(&self) -> u64 {
        self.metadata.domain_bytes
    }
    pub fn storage_bytes(&self) -> u64 {
        self.metadata.storage_bytes
    }
    pub fn project_workgroups(&self) -> u32 {
        self.metadata.project_workgroups
    }

    /// Re-check the port against the live linked graph's plan before binding
    /// its resources. A serialized plan is not authenticated by this method.
    pub fn matches_producer(&self, plan: &DevicePlan, counted: bool) -> bool {
        let Ok((links, histogram_hash)) = producer_port(plan, counted) else {
            return false;
        };
        self.metadata.producer_kernel == plan.kernel
            && self.metadata.producer_rows == plan.rows
            && self.metadata.producer_counted == counted
            && self.metadata.producer_histogram_hash == histogram_hash
            && self.metadata.projection_axes == links.projection
            && self.metadata.axis == links.histogram
            && self
                .density_line()
                .map_or(self.metadata.bins == links.bins, |port| {
                    plan.linked_program
                        .as_ref()
                        .and_then(|linked| linked.density_recipe(counted))
                        .is_some_and(|recipe| port.matches_density(&recipe))
                })
    }
}

fn invalid(message: &str) -> Diagnostic {
    Diagnostic::new("E_HISTOGRAM_CHART", message)
}

fn producer_port(plan: &DevicePlan, counted: bool) -> VizResult<(&LinkedViews, String)> {
    let mismatch = || invalid("expected a checked resident f32 linked histogram producer");
    let links = plan.links.as_ref().ok_or_else(mismatch)?;
    let link_program = plan.linked_program.as_ref().ok_or_else(mismatch)?;
    if plan.stage != Stage::Project
        || plan.precision != Precision::F32
        || !plan.resident
        || plan.grid.is_some()
        || plan.kernel.len() != 64
        || !plan
            .kernel
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        || !(1..=webgpu::MAX_GPU_PAIRS).contains(&plan.rows)
        || !(4..=128).contains(&links.bins)
        || links.projection[0] == links.projection[1]
        || plan
            .trace
            .as_ref()
            .is_none_or(|trace| trace.line || !trace.spatial || trace.points != plan.rows)
        || plan.transfers.readback != 0
        || !plan.buffers.iter().any(|buffer| {
            buffer.name == "linked_bins"
                && buffer.element == "u32"
                && buffer.elements == links.words()
                && buffer.bytes == links.words() * 4
                && buffer.produced_by == "linked_histogram"
        })
    {
        return Err(mismatch());
    }
    let canonical = standard_distribution()?;
    if link_program.standard_bin.as_deref() != Some(canonical.bin_id.as_str())
        || link_program.bin != canonical.bin_expression
    {
        return Err(invalid(
            "histogram consumer requires the canonical checked linked_bin definition",
        ));
    }
    let expected = link_program.histogram_recipe(links.bins, counted)?;
    if plan.linked_histogram.as_ref().is_none_or(|recipe| {
        recipe != &expected
            && (!counted
                || link_program
                    .histogram_recipe(links.bins, false)
                    .as_ref()
                    .ok()
                    != Some(recipe))
    }) {
        return Err(mismatch());
    }
    Ok((links, expected.shader_hash))
}

fn check_performance(
    def: &Def,
    kernel: &GpuKernel,
    bins: u32,
    workgroups: usize,
    storage: u64,
) -> VizResult<()> {
    // The conventional projection plan counts uploaded input and optional
    // host labels. This port produces its input on device and fixes the bounds.
    validate_performance(
        def,
        Some(kernel),
        Some(&DevicePlan {
            kernel: kernel.id.clone(),
            stage: Stage::Project,
            linked_program: None,
            precision: Precision::F32,
            rows: bins as usize,
            workgroups,
            resident: true,
            grid: None,
            trace: None,
            links: None,
            linked_histogram: None,
            bounds_workgroups: 1,
            passes: vec![],
            buffers: vec![],
            transfers: Transfers {
                upload: 0,
                readback: 0,
                metadata: 0,
                inspection: 0,
            },
            storage_bytes: storage as usize,
            allocations: 3,
            complexity: Complexity::Linear,
            reason: None,
        }),
    )
}
