//! Linear memory ABI. Buffers are owned by this module. No raw pointer is
//! dereferenced by Rust. JavaScript copies the output before the next call.
use crate::*;
use serde_json::json;
use std::cell::RefCell;
// SAFETY: a Wasm custom section is inert metadata, outside linear memory.
// The standalone exporter checks this before combining browser and native code.
#[used]
#[unsafe(link_section = "viz-lang.runtime")]
static RUNTIME_STAMP: [u8; 64] = *include_bytes!(concat!(env!("OUT_DIR"), "/runtime.id"));
use viz_lang_compiler::{
    VOLUME_WGSL, VolumeColumnPlan, VolumeColumnRequest, VolumeColumnSource, VolumeGrid,
    VolumeMetadata, VolumePlan, VolumeStyle, VolumeView, volume_surface_shader,
};

struct VolumeRecipe {
    plan: VolumePlan,
    field_id: Option<&'static str>,
    column_source: VolumeColumnSource,
    column: Option<VolumeColumnPlan>,
}

// Bound both the encoded requests and the logical data behind retained
// handles. Typed requests carry only a descriptor, not the materialized points.
// The charge excludes allocator overhead, temporary scenes and spare capacity.
struct SavedLayout {
    chart: Chart,
    domains: Option<[[f64; 2]; 2]>,
    charge: usize,
}

// Optional scene ABI for hosts able to copy typed records. All fields are
// initialized. The f64 channels start at byte 0, position at 24, and three
// u32 indices at 36. Rectangles are sparse, indexed from one (zero = none).
#[repr(C)]
struct PackedHit {
    value: [f64; 3],
    pos: [f32; 3],
    index: u32,
    series: u32,
    rectangle: u32,
}
const _: () = assert!(std::mem::size_of::<PackedHit>() == 48);

#[derive(Default)]
struct Exchange {
    input: Vec<u8>,
    metadata: Vec<u8>,
    // Only pointer-free, successful semantic queries may reuse the last
    // serialized reply. Never cache device work, input handles or receipts.
    last_query: Vec<u8>,
    scene: Scene,
    hits: Vec<PackedHit>,
    rectangles: Vec<[f32; 4]>,
    sampled_bands: Vec<[f64; 2]>,
    contour_segments: Vec<[f64; 4]>,
    layouts: std::collections::BTreeMap<u32, SavedLayout>,
    flights: std::collections::BTreeMap<u32, flight::FlightScene>,
    // A borrowed eleven-value pose with an optional climb history. JS
    // consumes the values synchronously before making another call.
    telemetry: [f64; 29],
    volumes: std::collections::BTreeMap<u32, VolumeRecipe>,
    // Temporary borrow for the synchronous JS copy. Only the plan survives
    // the next call. Input grids are never retained by volume handles.
    volume_output: Option<VolumeGrid>,
    seed_output: Vec<[f32; 2]>,
    flow_canvas_output: Vec<[f64; 3]>,
    linked_normalization_output: Vec<[f32; 3]>,
    arrow_output: Vec<u8>,
    words: Vec<u32>,
    cpu: std::rc::Rc<[u8]>,
    blocks: std::collections::BTreeMap<u32, prepare::Dense>,
    streams: std::collections::BTreeMap<u32, Vec<u8>>,
    arrow_streams: stream::Streams,
    next: u32,
}
thread_local! {static BUFFERS:RefCell<Exchange>=RefCell::default();}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Analyze {
        source: String,
    },
    Catalog,
    Closure {
        source: String,
        name: String,
    },
    Evaluate {
        source: String,
        name: String,
        arguments: String,
    },
    FlightOpen {
        raw: String,
        expected_frame: Option<flight::FlightFrame>,
    },
    FlightProject {
        id: u32,
        chart: flight::FlightProjection,
    },
    FlightPlan {
        raw: String,
        spec_json: String,
    },
    FlowProfile {
        request: flow_profile::ProfileRequest,
    },
    FlowCanvas {
        request: flow_profile::CanvasBatch,
    },
    RidgeProfile {
        request: ridge_profile::RidgeProfileRequest,
    },
    SignalLag {
        input: signal::SignalInput,
        request: signal::SignalRequest,
    },
    VolumeProfile {
        scene: String,
        request: volume_profile::ProfileRequest,
    },
    Contours {
        spec: Box<contour::ContourSpec>,
        ipc: u32,
    },
    VolumeOpen {
        metadata: Option<Box<VolumeMetadata>>,
        ipc: Option<u32>,
    },
    VolumeColumnPlan {
        id: u32,
        source: Option<String>,
        name: Option<String>,
        stock: Option<String>,
    },
    VolumeColumnSelect {
        id: u32,
        plan: String,
        request: VolumeColumnRequest,
    },
    VolumeFrame {
        id: u32,
        size: [u32; 2],
        view: VolumeView,
        inspect: Option<[u32; 3]>,
        #[serde(default)]
        style: VolumeStyle,
    },
    VolumeShader {
        #[serde(default)]
        style: VolumeStyle,
    },
    LunarCatalogues {
        gazetteer: Value,
        apollo: Value,
    },
    Planet,
    Orbit {
        day: f64,
        elements: Option<orbit::OrbitElements>,
        path: Option<usize>,
    },
    ReferenceSample {
        source: String,
        name: String,
        rows: Vec<Value>,
    },
    FlowClock {
        start_s: f64,
        dt_s: f64,
        steps: u32,
    },
    FlowSeeds {
        recipe: flow_seed::FlowSeedRecipe,
    },
    FlowField {
        source: String,
        u: String,
        v: String,
        advance: Option<String>,
    },
    ProjectionDensity {
        source: String,
        name: String,
        counted: bool,
        shader_hash: Option<String>,
    },
    LinkedNormalize {
        points: Vec<[f32; 3]>,
        expected: String,
    },
    HistogramChart {
        source: String,
        name: String,
        rows: usize,
        counted: bool,
        port: Option<String>,
        kernel: Option<String>,
        consumer: String,
        chart: String,
    },
    LinkedCompaction {
        source: String,
        name: String,
        kernel: String,
    },
    LinkLayout {
        width: f32,
        height: f32,
    },
    Sphere {
        points: Vec<[f64; 2]>,
    },
    DecodeGltf {
        ipc: u32,
    },
    Fields {
        source: String,
        name: String,
    },
    Preview {
        source: String,
        name: String,
        fields: Vec<viz_lang_compiler::editor::FieldEdit>,
    },
    Emit {
        source: String,
        name: String,
        target: String,
        #[serde(default)]
        receipts: Vec<viz_lang_compiler::Receipt>,
    },
    Compile {
        source: String,
        name: String,
        gpu: bool,
        receipts: Vec<viz_lang_compiler::Receipt>,
    },
    ExportArrow {
        block: prepare::Block,
        metadata: std::collections::BTreeMap<String, String>,
        fields: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
        batch_rows: Option<usize>,
    },
    Inspect {
        ipc: u32,
        #[serde(default)]
        sha256: bool,
    },
    ArrowStreamOpen {
        source: String,
        name: String,
        rows: usize,
        #[serde(default)]
        sha256: bool,
    },
    ArrowStreamStep {
        id: u32,
    },
    ArrowStreamFinish {
        id: u32,
    },
    ArrowStreamClose {
        id: u32,
    },
    Ir {
        source: String,
        name: String,
        #[serde(default)]
        flow: bool,
        #[serde(default)]
        trace: bool,
        args: Option<Vec<f64>>,
    },
    Graph {
        source: String,
        name: String,
    },
    GraphFlow {
        source: String,
        name: String,
        focus: Option<String>,
    },
    Match {
        request: Value,
    },
    EvaluatePair {
        source: String,
        name: String,
        fixture_json: String,
    },
    PreviewRequirements {
        source: String,
        name: String,
        input_json: String,
        fixture_review_json: String,
        fixture: String,
        edits: Vec<expectation::fields::AssertionEdit>,
    },
    ReviewFixtures {
        source: String,
        name: String,
        input_json: String,
        fixture_review_json: String,
    },
    Compare {
        source: String,
        spec: compare::Spec,
    },
    Finish {
        source: String,
        name: String,
        labels: Vec<String>,
        counts: Vec<usize>,
    },
    ReviewArrow {
        #[serde(deserialize_with = "arrow_revision::deserialize_arrow_snapshot")]
        before: arrow_revision::ArrowSnapshotInput,
        #[serde(deserialize_with = "arrow_revision::deserialize_arrow_snapshot")]
        after: arrow_revision::ArrowSnapshotInput,
        #[serde(default, deserialize_with = "arrow_revision::deserialize_review_key")]
        key: Option<String>,
    },
    BrushEndpoint {
        brush: BrushPlacement,
        endpoint: BrushEndpoint,
        value: f64,
    },
    BrushStep {
        brush: BrushPlacement,
        endpoint: BrushEndpoint,
        steps: i32,
    },
    AlignTime {
        source: String,
        request: time_alignment::TimeAlignmentRequest,
    },
    ReviewData {
        before: data_revision::SnapshotInput,
        after: data_revision::SnapshotInput,
    },
    SnapshotData {
        input: prepare::SnapshotInput,
    },
    Prepare {
        ipc: Option<u32>,
        block: Option<prepare::Block>,
        data: prepare::Dataset,
        receipts: Vec<viz_lang_compiler::Receipt>,
        dispatch: bool,
        #[serde(default)]
        retain: bool,
    },
    Layout {
        ranges: Option<[[f64; 2]; 3]>,
        domains: Option<[[f64; 2]; 2]>,
        chart: Chart,
        width: f32,
        height: f32,
        #[serde(default)]
        retain: bool,
    },
    LayoutTable {
        source: String,
        name: Option<String>,
        block: prepare::Block,
        width: f32,
        height: f32,
    },
    Relayout {
        id: u32,
        width: f32,
        height: f32,
    },
}

impl Exchange {
    fn layout_charge(&self, chart: &Chart) -> VizResult<usize> {
        use std::mem::{size_of, size_of_val};
        let mut bytes = size_of::<Chart>()
            + chart.title.len()
            + chart.axes.iter().map(String::len).sum::<usize>()
            + size_of_val(chart.series.as_slice())
            + size_of_val(chart.categories.as_slice())
            + chart.categories.iter().map(String::len).sum::<usize>()
            + size_of_val(chart.facets.as_slice());
        for series in &chart.series {
            bytes += series.name.len() + size_of_val(series.points.as_slice());
        }
        for facet in &chart.facets {
            bytes += facet.label.len()
                + size_of_val(facet.slots.as_slice())
                + size_of_val(facet.source_rows.as_slice());
        }
        if let Some(bounds) = &chart.uncertainty {
            bytes += size_of_val(bounds.as_slice());
        }
        if let Some(times) = &chart.frame_times {
            bytes += size_of_val(times.as_slice());
        }
        if let Some(keys) = &chart.selection_keys {
            bytes += keys.column.len()
                + size_of_val(keys.values.as_slice())
                + keys.values.iter().map(String::len).sum::<usize>();
        }
        if let Some(interaction) = &chart.interaction {
            if let Some(timeline) = &interaction.timeline {
                bytes += timeline.column.len();
            }
            if let Some(key) = &interaction.key {
                bytes += key.len();
            }
            if let Some(brush) = &interaction.brush {
                bytes += brush.label.len();
            }
            bytes += size_of_val(interaction.guides.as_slice())
                + interaction
                    .guides
                    .iter()
                    .map(|guide| guide.label.len())
                    .sum::<usize>();
            bytes += size_of_val(interaction.callouts.as_slice())
                + interaction
                    .callouts
                    .iter()
                    .map(|callout| callout.label.len())
                    .sum::<usize>();
        }
        let charge = bytes.max(self.input.len());
        let used = self
            .layouts
            .values()
            .map(|saved| saved.charge)
            .sum::<usize>();
        if self.layouts.len() >= 16 || used.saturating_add(charge) > 32 * 1024 * 1024 {
            return Err(Diagnostic::new(
                "E_LAYOUT_LIMIT",
                "release a retained layout before opening another",
            ));
        }
        Ok(charge)
    }

    fn store_layout(&mut self, chart: Chart, domains: Option<[[f64; 2]; 2]>, charge: usize) -> u32 {
        loop {
            self.next = self.next.wrapping_add(1).max(1);
            if !self.layouts.contains_key(&self.next) {
                break;
            }
        }
        self.layouts.insert(
            self.next,
            SavedLayout {
                chart,
                domains,
                charge,
            },
        );
        self.next
    }
}

fn scene_reply(b: &mut Exchange, handle: Option<u32>, packed: bool) -> Value {
    let scene = &mut b.scene;
    if packed {
        b.hits.clear();
        b.rectangles.clear();
        b.hits.reserve(scene.hits.len());
        for hit in std::mem::take(&mut scene.hits) {
            let rectangle = if let Some(bounds) = hit.bounds {
                b.rectangles.push(bounds);
                b.rectangles.len() as u32
            } else {
                0
            };
            b.hits.push(PackedHit {
                value: hit.value,
                pos: hit.pos,
                index: hit.index as u32,
                series: hit.series as u32,
                rectangle,
            });
        }
    }
    let buffer = |v: &[f32]| json!([v.as_ptr() as usize, v.len()]);
    let mut reply = json!({"scene":scene,"triangles":buffer(&scene.triangles),
        "lines":buffer(&scene.lines),"dots":buffer(&scene.dots)});
    if packed {
        reply["hit_records"] = json!([b.hits.as_ptr() as usize, b.hits.len()]);
        reply["hit_rectangles"] = json!([b.rectangles.as_ptr() as usize, b.rectangles.len()]);
    }
    if let Some(id) = handle {
        reply["handle"] = json!(id);
        reply["retention_charge_bytes"] = json!(b.layouts[&id].charge);
    }
    reply
}

#[unsafe(no_mangle)]
pub extern "C" fn layout_close(id: u32) {
    BUFFERS.with_borrow_mut(|b| {
        b.layouts.remove(&id);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn flight_close(id: u32) {
    BUFFERS.with_borrow_mut(|b| {
        b.flights.remove(&id);
    });
}

// Same sample path as flight-plan. A zero pointer rejects a closed scene or
// non-finite time. No JSON encode, allocation or input copy during scrubbing.
#[unsafe(no_mangle)]
pub extern "C" fn flight_sample(id: u32, elapsed: f64, climb: bool) -> usize {
    BUFFERS.with_borrow_mut(|b| {
        let Some(scene) = b.flights.get(&id) else {
            return 0;
        };
        let Ok(s) = scene.sample(elapsed) else {
            return 0;
        };
        let [east, north, up] = s.position;
        let out = &mut b.telemetry;
        out[..11].copy_from_slice(&[
            s.t,
            east,
            north,
            up,
            s.heading,
            s.pitch,
            s.bank,
            s.airspeed,
            s.wind_from,
            s.wind_speed,
            s.vertical,
        ]);
        if climb {
            let start = (s.t - 30.).max(0.);
            for i in 0..=16 {
                let t = start + (s.t - start) * i as f64 / 16.;
                let Ok(history) = scene.sample(t) else {
                    return 0;
                };
                if i == 0 {
                    out[11] = history.position[2];
                }
                out[12 + i] = history.vertical;
            }
        }
        out.as_ptr() as usize
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn volume_close(id: u32) {
    BUFFERS.with_borrow_mut(|b| {
        b.volumes.remove(&id);
        b.volume_output = None;
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn reserve(n: usize) -> usize {
    BUFFERS.with_borrow_mut(|b| {
        b.volume_output = None;
        b.seed_output = Vec::new();
        b.arrow_output = Vec::new();
        b.input.resize(n, 0);
        b.input.as_mut_ptr() as usize
    })
}

fn compute(b: &mut Exchange, request: Request, packed: bool) -> VizResult<Value> {
    match request {
        Request::ArrowStreamOpen {
            source,
            name,
            rows,
            sha256,
        } => b.arrow_streams.open(source, name, rows, sha256),
        Request::ArrowStreamStep { id } => b.arrow_streams.step(id),
        Request::ArrowStreamFinish { id } => b.arrow_streams.finish(id),
        Request::ArrowStreamClose { id } => {
            b.arrow_streams.close(id);
            Ok(Value::Null)
        }
        Request::LinkLayout { width, height } => {
            Ok(json!(viz_lang_compiler::link_layout(width, height)?))
        }
        Request::FlightPlan { raw, spec_json } => flight_plan::flight_plan(&raw, &spec_json),
        Request::FlightOpen {
            raw,
            expected_frame,
        } => {
            if b.flights.len() >= 8 {
                return Err(Diagnostic::new(
                    "E_FLIGHT_HANDLE",
                    "at most eight open flight scenes",
                ));
            }
            let scene = flight::check_flight_scene(&raw, expected_frame.as_ref())?;
            let id = loop {
                b.next = b.next.wrapping_add(1).max(1);
                if !b.flights.contains_key(&b.next) {
                    break b.next;
                }
            };
            let reply = json!({"id":id,"metadata":scene.metadata(),"timeline":scene.timeline()});
            b.flights.insert(id, scene);
            Ok(reply)
        }
        Request::FlightProject { id, chart } => {
            let scene = b
                .flights
                .get(&id)
                .ok_or_else(|| Diagnostic::new("E_FLIGHT_HANDLE", "unknown flight scene"))?;
            Ok(json!(scene.project(chart)))
        }
        Request::VolumeShader { style } => {
            let wgsl = match style {
                VolumeStyle::RayMarch => VOLUME_WGSL,
                VolumeStyle::Surface => volume_surface_shader()?,
            };
            Ok(json!({"wgsl": wgsl, "shader_hash": viz_lang_compiler::hash(&wgsl)}))
        }
        Request::FlowProfile { request } => flow_profile::public_profile(request),
        Request::FlowCanvas { request } => {
            flow_profile::canvas_batch(request, &mut b.flow_canvas_output)?;
            Ok(
                json!({"rows":[b.flow_canvas_output.as_ptr() as usize,b.flow_canvas_output.len()*3]}),
            )
        }
        Request::RidgeProfile { request } => ridge_profile::public_profile(request),
        Request::SignalLag { input, request } => signal::signal_lag(input, request),
        Request::VolumeProfile { scene, request } => {
            volume_profile::public_profile(&scene, request)
        }
        Request::Contours { spec, ipc } => {
            let bytes = b
                .streams
                .get(&ipc)
                .ok_or_else(|| Diagnostic::new("E_CONTOUR", "unknown sample plane"))?;
            if bytes.len() > 128 * 128 * 4 || !bytes.len().is_multiple_of(4) {
                return Err(Diagnostic::new(
                    "E_CONTOUR",
                    "expected at most 128 × 128 little-endian Float32 samples",
                ));
            }
            let values = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(f32::from_le_bytes)
                .collect::<Vec<_>>();
            if packed {
                let rows = &mut b.contour_segments;
                let mut reply = contour::packed_contours(&spec, &values, rows)?;
                reply["segment_records"] = json!([rows.as_ptr() as usize, rows.len()]);
                Ok(reply)
            } else {
                contour::contours(&spec, &values)
            }
        }
        Request::VolumeOpen { metadata, ipc } => {
            if b.volumes.len() >= 32 {
                return Err(Diagnostic::new(
                    "E_VOLUME_LIMIT",
                    "at most 32 live volume recipes",
                ));
            }
            let (grid, field_id) = match (metadata, ipc) {
                (None, None) => (volume::thermal_grid()?, Some(volume::THERMAL_FIELD_ID)),
                (Some(metadata), Some(id)) => {
                    let bytes = b
                        .streams
                        .get(&id)
                        .ok_or_else(|| Diagnostic::new("E_VOLUME", "unknown volume input"))?;
                    (volume::decode_grid(*metadata, bytes)?, None)
                }
                _ => {
                    return Err(Diagnostic::new(
                        "E_VOLUME",
                        "provide both metadata and sample bytes",
                    ));
                }
            };
            let plan = grid.plan([480, 320])?;
            loop {
                b.next = b.next.wrapping_add(1).max(1);
                if !b.volumes.contains_key(&b.next) {
                    break;
                }
            }
            let id = b.next;
            let mut reply = json!({"id":id,"checker":&*viz_lang_compiler::CHECKER,
                "metadata":grid.metadata(),"plan":plan,"field_id":field_id,"sample_sha256":grid.sample_sha256()});
            let column_source = grid.column_source();
            if field_id.is_some() {
                reply["samples"] = json!([grid.values().as_ptr() as usize, grid.values().len()]);
                b.volume_output = Some(grid);
            }
            b.volumes.insert(
                id,
                VolumeRecipe {
                    plan,
                    field_id,
                    column_source,
                    column: None,
                },
            );
            Ok(reply)
        }
        Request::VolumeColumnPlan {
            id,
            source,
            name,
            stock,
        } => {
            let recipe = b
                .volumes
                .get_mut(&id)
                .ok_or_else(|| Diagnostic::new("E_VOLUME_HANDLE", "unknown volume recipe"))?;
            let (source, name) = match (source, name, stock.as_deref()) {
                (None, None, Some("plume_profile")) => (
                    include_str!("../examples/plume_profile.viz").into(),
                    "plume_profile".into(),
                ),
                (None, None, Some("shelf_profile")) => (
                    include_str!("../examples/shelf_profile.viz").into(),
                    "shelf_profile".into(),
                ),
                (None, None, None) => (
                    recipe.column_source.local_chart_source(),
                    "voxel_profile".into(),
                ),
                (Some(source), Some(name), None) => (source, name),
                _ => {
                    return Err(Diagnostic::new(
                        "E_VOLUME_COLUMN",
                        "provide both chart source and name",
                    ));
                }
            };
            let program = parse(&source)?;
            let plan = VolumeColumnPlan::compile(&recipe.column_source, &program, &name)?;
            let reply = json!({"plan":plan,"source":source,"axis_positions":plan.source.axis_positions(),
                "wgsl":plan.transport_wgsl(),"trace":plan.trace_wgsl()});
            recipe.column = Some(plan);
            Ok(reply)
        }
        Request::VolumeColumnSelect { id, plan, request } => {
            let column = b
                .volumes
                .get(&id)
                .and_then(|recipe| recipe.column.as_ref())
                .filter(|column| column.id == plan)
                .ok_or_else(|| {
                    Diagnostic::new("E_STALE", "unknown or replaced checked volume column")
                })?;
            Ok(json!(column.select(&request)?))
        }
        Request::VolumeFrame {
            id,
            size,
            view,
            inspect,
            style,
        } => {
            let recipe = b
                .volumes
                .get(&id)
                .ok_or_else(|| Diagnostic::new("E_VOLUME_HANDLE", "unknown volume recipe"))?;
            let mut plan = recipe.plan.for_size(size)?;
            if style != plan.style() {
                plan = plan.for_style(style)?;
            }
            let uniforms = plan.uniforms(&view)?;
            let identity = volume::study_identity(&plan, &view, inspect, recipe.field_id)?;
            Ok(json!({"plan":plan,"uniforms":uniforms,"identity":identity}))
        }
        Request::LunarCatalogues { gazetteer, apollo } => {
            Ok(json!(lunar::check_catalogues(gazetteer, apollo)?))
        }
        Request::Planet => Ok(
            json!({"wgsl":viz_lang_compiler::PLANET_WGSL,"uniform_bytes":160,"texture_coordinates":"longitude east, latitude north","frame":"right handed, +Z north"}),
        ),
        Request::Orbit {
            day,
            elements,
            path,
        } => {
            let bad = |e: orbit::OrbitError| Diagnostic::new("E_ORBIT", e.to_string());
            let orbit = if let Some(e) = elements {
                orbit::Orbit::new(e).map_err(bad)?
            } else {
                orbit::Orbit::moon()
            };
            let state = orbit.sample(day).map_err(bad)?;
            let mut v = json!(state);
            if let Some(n) = path {
                v["path"] = json!(orbit.sample_path(n).map_err(bad)?);
                v["elements"] = json!(orbit.elements());
            }
            Ok(v)
        }
        Request::Catalog => viz_lang_compiler::stdlib::catalog(),
        Request::Sphere { points } => {
            if points.len() > 1_048_576 {
                return Err(Diagnostic::new("E_LIMIT", "too many coordinates"));
            }
            let vectors = points
                .into_iter()
                .map(|[lon_deg, lat_deg]| {
                    coordinates::lon_lat_to_unit_sphere(coordinates::LonLat { lon_deg, lat_deg })
                })
                .collect::<VizResult<Vec<_>>>()?;
            Ok(json!(vectors))
        }
        Request::DecodeGltf { ipc } => {
            let bytes = b
                .streams
                .get(&ipc)
                .ok_or_else(|| Diagnostic::new("E_GLTF", "unknown mesh stream"))?;
            Ok(json!(gltf::decode(bytes)?))
        }
        Request::Closure { source, name } => {
            let (entry, _) = session::checked(&source)?;
            let program = viz_lang_compiler::stdlib::closure(&entry.program, &name)?;
            let text = viz_lang_compiler::render(&program);
            if viz_lang_compiler::parse(&text)? != program {
                return Err(Diagnostic::new(
                    "E_PROJECTION",
                    "definition closure does not round-trip",
                )
                .at(&name));
            }
            Ok(
                json!({"source":text,"name":name,"id":entry.report.facts[&name].id,
                "definitions":program.keys().collect::<Vec<_>>()}),
            )
        }
        Request::Evaluate {
            source,
            name,
            arguments,
        } => {
            let (entry, _) = session::checked(&source)?;
            // Use JSON text at the boundary so JS never silently rounds i64
            // inputs or outputs. The pure interpreter enforces its own budget.
            let args = serde_json::from_str(&arguments).map_err(|e| {
                Diagnostic::new("E_ARG", format!("expected JSON arguments: {e}")).at(&name)
            })?;
            let result = viz_lang_compiler::run(&entry.program, &name, args)?;
            Ok(json!({"name":name,"id":entry.report.facts[&name].id,"result":result.to_string()}))
        }
        Request::ReferenceSample { source, name, rows } => {
            // This is a bounded numerical inspection. It never reports a
            // completed device plan or supplies replacement target evidence.
            if rows.is_empty() || rows.len() > 4096 {
                return Err(Diagnostic::new(
                    "E_LIMIT",
                    "a reference sample needs 1 to 4,096 input rows",
                ));
            }
            let (entry, _) = session::checked(&source)?;
            let Some(Body::Chart(plot)) = entry.program.get(&name).map(|d| &d.body) else {
                return Err(
                    Diagnostic::new("E_CHART", "reference inspection expects a chart").at(&name),
                );
            };
            let chart = bind_checked(&entry.program, &name, &rows, vec![])?;
            Ok(
                json!({"chart":chart,"links":plot.links,"id":entry.report.facts[&name].id,
                "rows":rows.len(),"purpose":"reference_inspection","precision":"f64","device_plan_executed":false}),
            )
        }
        Request::FlowClock {
            start_s,
            dt_s,
            steps,
        } => Ok(json!(viz_lang_compiler::FlowField::clock(
            start_s, dt_s, steps
        )?)),
        Request::FlowSeeds { recipe } => {
            if recipe.count()? > 65_536 {
                return Err(Diagnostic::new(
                    "E_FLOW",
                    "Wasm accepts at most 65,536 flow seeds",
                ));
            }
            let seeds = recipe.seeds()?;
            b.seed_output = seeds.points;
            Ok(
                json!({"points":[b.seed_output.as_ptr() as usize,b.seed_output.len()*2],
                "sha256":seeds.sha256}),
            )
        }
        Request::FlowField {
            source,
            u,
            v,
            advance,
        } => {
            let (entry, _) = session::checked(&source)?;
            let field = if let Some(advance) = advance {
                viz_lang_compiler::FlowField::compile_with_advance(
                    &entry.program,
                    [&u, &v],
                    &advance,
                )?
            } else {
                viz_lang_compiler::FlowField::compile(&entry.program, [&u, &v])?
            };
            let mut reply = json!(field);
            reply["transport"] = json!(field.transport_recipe()?);
            Ok(reply)
        }
        Request::LinkedNormalize { points, expected } => {
            linked_normalization::normalize(
                &points,
                &expected,
                &mut b.linked_normalization_output,
            )?;
            Ok(
                json!({"points":[b.linked_normalization_output.as_ptr() as usize,
                b.linked_normalization_output.len()*3]}),
            )
        }
        Request::HistogramChart {
            source,
            name,
            rows,
            counted,
            port,
            kernel,
            consumer,
            chart,
        } => {
            let (producer, _) = session::checked(&source)?;
            let (module, _) = producer.module(&name)?;
            if kernel.as_ref().is_some_and(|id| id != &module.kernel.id) {
                return Err(Diagnostic::new(
                    "E_HISTOGRAM_CHART",
                    "linked producer kernel differs from the retained projection",
                )
                .at(&name));
            }
            let plan = module
                .kernel
                .plan_linked_rows(&producer.program[&name], rows)?;
            let (target, _) = session::checked(&consumer)?;
            use viz_lang_compiler::HistogramChart;
            let recipe = match port.as_deref() {
                None | Some("histogram") => {
                    HistogramChart::compile(&plan, counted, &target.program, &chart)
                }
                Some("density-line") => {
                    HistogramChart::compile_density_line(&plan, counted, &target.program, &chart)
                }
                Some(_) => Err(Diagnostic::new(
                    "E_HISTOGRAM_CHART",
                    "unknown checked chart input port",
                )),
            }?;
            // Only the runtime path, with an exact producer pin, needs code.
            if kernel.is_some() {
                Ok(json!(recipe))
            } else {
                Ok(recipe.description())
            }
        }
        Request::ProjectionDensity {
            source,
            name,
            counted,
            shader_hash,
        } => {
            use viz_lang_compiler::{Precision, Stage};
            let (entry, _) = session::checked(&source)?;
            let (module, _) = entry.module(&name)?;
            let k = &module.kernel;
            if k.stage == Stage::Project
                && k.precision == Precision::F32
                && k.marks == 1
                && let Some(recipe) = k
                    .linked_program
                    .as_ref()
                    .and_then(|p| p.density_recipe(counted))
            {
                if let Some(expected) = shader_hash {
                    if recipe.shader_hash != expected {
                        return Err(Diagnostic::new(
                            "E_LINKED_DENSITY",
                            "density shader differs from the checked linked plan",
                        )
                        .at(&name));
                    }
                    Ok(
                        json!({"shaderHash":recipe.shader_hash,"counted":counted,"suffix":recipe.suffix}),
                    )
                } else {
                    Ok(recipe.description())
                }
            } else {
                Ok(Value::Null)
            }
        }
        Request::LinkedCompaction {
            source,
            name,
            kernel,
        } => {
            use viz_lang_compiler::{Precision, Stage};
            let (entry, _) = session::checked(&source)?;
            let (module, _) = entry.module(&name)?;
            let k = &module.kernel;
            let unsupported = || {
                Diagnostic::new(
                    "E_COMPACTION",
                    "expected the exact checked single-mark linked f32 projection",
                )
                .at(&name)
            };
            if k.id != kernel
                || k.stage != Stage::Project
                || k.precision != Precision::F32
                || k.marks != 1
            {
                return Err(unsupported());
            }
            let program = k.linked_program.as_ref().ok_or_else(unsupported)?;
            let viz_lang_compiler::Body::Chart(plot) = &entry.program[&name].body else {
                return Err(unsupported());
            };
            let links = plot.links.as_ref().ok_or_else(unsupported)?;
            Ok(json!(program.compaction_recipe_with_bins(links.bins)?))
        }
        Request::Fields { source, name } => {
            let (entry, _) = session::checked(&source)?;
            Ok(json!(viz_lang_compiler::editor::fields(
                &entry.program,
                &entry.report.facts,
                &name
            )?))
        }
        Request::Preview {
            source,
            name,
            fields,
        } => {
            let (base, _) = session::checked(&source)?;
            let p =
                viz_lang_compiler::editor::edit(&base.program, &base.report.facts, &name, &fields)?;
            let candidate = viz_lang_compiler::render(&p);
            let (new, _) = session::checked(&candidate)?;
            if new.program != p {
                return Err(Diagnostic::new(
                    "E_PROJECTION",
                    "edit cannot round-trip through source",
                )
                .at(&name));
            }
            let before = viz_lang_compiler::visual_graph(&base.program, &base.report.facts, &name)?;
            let after = viz_lang_compiler::visual_graph(&p, &new.report.facts, &name)?;
            let changes = viz_lang_compiler::classify_changes(&before, &after)
                .into_iter()
                .filter(|c| c.change != viz_lang_compiler::ChangeKind::Unchanged)
                .collect::<Vec<_>>();
            let affected = new
                .report
                .facts
                .iter()
                .filter_map(|(n, f)| (f.id != base.report.facts[n].id).then_some(n))
                .collect::<Vec<_>>();
            Ok(
                json!({"name":name,"source":candidate,"before":before.root,"after":after.root,
                "changes":changes,"affected":affected,"fields":viz_lang_compiler::editor::fields(&p,&new.report.facts,&name)?,
                "calls":new.report.facts[&name].calls,"laws":new.report.laws}),
            )
        }
        Request::Analyze { source } => {
            let (entry, reused) = session::checked(&source)?;
            let p = &entry.program;
            let report = &entry.report;
            let definitions:std::collections::BTreeMap<_,_>=p.iter().map(|(n,d)|{
                let fact=&report.facts[n];
                (n,json!({"id":fact.id,"kind":d.kind(),"public":d.public,"signature":fact.signature,
                    "calls":fact.calls,"needs":d.needs,"parameters":d.params,"returns":d.ret,
                    "requires":d.requires.len(),"ensures":d.ensures.len()}))
            }).collect();
            Ok(
                json!({"checker":&*viz_lang_compiler::CHECKER,"definitions":definitions,
                "canonical":entry.canonical(),"laws":report.laws,"cache_hit":reused,
                "checked":if reused{&[][..]}else{report.checked.as_slice()},"reused_types":if reused{p.len()}else{report.reused.len()},
                "checks":["types","effects","bounded_laws"],"solver":"external"}),
            )
        }
        Request::Emit {
            source,
            name,
            target,
            receipts,
        } => {
            let (entry, reused) = session::checked(&source)?;
            let def = entry
                .program
                .get(&name)
                .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such definition").at(&name))?;
            let mut result = json!({"name":name,"id":entry.report.facts[&name].id,
                "cache":{"program":reused},"parameters":def.params,"returns":def.ret});
            let gpu = match target.as_str() {
                "auto" => matches!(def.body, Body::Chart(_)),
                "webgpu" => true,
                "wasm" => false,
                _ => return Err(Diagnostic::new("E_TARGET", "expected auto, wasm or webgpu")),
            };
            if gpu {
                let (compiled, hit) = entry.module(&name)?;
                let k = &compiled.kernel;
                let proof = receipts
                    .iter()
                    .find(|r| k.accepts(&entry.program, &entry.report.facts, r));
                result["target"] = json!("webgpu");
                result["wgsl"] = json!(k.wgsl);
                result["abi"] = json!(k.abi());
                result["proof_required"] = json!(k.obligations);
                result["dispatch_eligible"] = json!(proof.is_some() || k.obligations.is_empty());
                result["cache"]["module"] = json!(hit);
                result["binary"] = json!([compiled.bytes.as_ptr() as usize, compiled.bytes.len()]);
            } else {
                let (bytes, hit) = entry.scalar(&name)?;
                b.cpu = bytes;
                result["cache"]["module"] = json!(hit);
                result["target"] = json!("wasm");
                result["binary"] = json!([b.cpu.as_ptr() as usize, b.cpu.len()]);
            }
            Ok(result)
        }
        Request::Compile {
            source,
            name,
            gpu,
            receipts,
        } => {
            let (entry, _) = session::checked(&source)?;
            let p = &entry.program;
            let report = &entry.report;
            let def = p
                .get(&name)
                .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such function").at(&name))?;
            if gpu && !matches!(def.body, Body::Kernel(_)) {
                return Err(Diagnostic::new(
                    "E_KERNEL",
                    "GPU column mapping expects a declared kernel",
                )
                .at(&name));
            }
            b.cpu = entry.scalar(&name)?.0;
            let mut meta = json!({"name":name,"id":report.facts[&name].id,"parameters":def.params,
                                 "result":def.ret,"cpu":[b.cpu.as_ptr() as usize,b.cpu.len()]});
            if gpu {
                let (compiled, _) = entry.module(&name)?;
                let k = &compiled.kernel;
                let proof = receipts.iter().find(|r| k.accepts(p, &report.facts, r));
                meta["abi"] = json!(k.abi());
                meta["proof"] = json!(proof);
                if k.obligations.is_empty() || proof.is_some() {
                    meta["module"] =
                        json!([compiled.bytes.as_ptr() as usize, compiled.bytes.len()]);
                }
            }
            Ok(meta)
        }
        Request::ExportArrow {
            block,
            metadata,
            fields,
            batch_rows,
        } => {
            let dense = b
                .blocks
                .get(&block.id)
                .ok_or_else(|| Diagnostic::new("E_DENSE", "unknown or closed dense input"))?;
            let kind = match block.precision {
                viz_lang_compiler::Precision::F32 => viz_lang_arrow::Kind::F32,
                viz_lang_compiler::Precision::I32 => viz_lang_arrow::Kind::I32,
            };
            b.arrow_output = viz_lang_arrow::DenseStream {
                kind,
                columns: &block.columns,
                words: &dense.words,
                metadata,
                field_metadata: fields,
                batch_rows,
            }
            .encode()
            .map_err(|e| Diagnostic::new("E_ARROW_EXPORT", e))?;
            Ok(json!({"bytes":[b.arrow_output.as_ptr() as usize,b.arrow_output.len()]}))
        }
        Request::Inspect { ipc, sha256 } => {
            use sha2::{Digest, Sha256};
            let bytes = b
                .streams
                .get(&ipc)
                .ok_or_else(|| Diagnostic::new("E_ARROW", "unknown stream"))?;
            let mut info = input::inspect_arrow(bytes)?;
            if sha256 {
                info["ipc_sha256"] = json!(format!("{:x}", Sha256::digest(bytes)));
            }
            Ok(info)
        }
        Request::GraphFlow {
            source,
            name,
            focus,
        } => {
            let (entry, _) = session::checked(&source)?;
            let graph =
                viz_lang_compiler::visual_graph(&entry.program, &entry.report.facts, &name)?;
            Ok(json!(graph_flow(&graph, focus.as_deref())?))
        }
        Request::Ir {
            source,
            name,
            flow,
            trace,
            args,
        } => {
            let (entry, _) = session::checked(&source)?;
            let plan = entry.numeric_plan(&name)?;
            match (flow, trace, args) {
                (false, false, None) => Ok(json!(plan)),
                (true, false, None) => Ok(json!(crate::numeric_flow(&plan)?)),
                (false, false, Some(values)) => Ok(json!(plan.evaluate(&values)?)),
                (false, true, Some(values)) => Ok(json!(plan.trace(&values)?)),
                _ => Err(Diagnostic::new(
                    "E_REQUEST",
                    "choose flow, or pass args for execution or a trace",
                )),
            }
        }
        Request::Graph { source, name } => {
            let (entry, _) = session::checked(&source)?;
            Ok(json!(viz_lang_compiler::visual_graph(
                &entry.program,
                &entry.report.facts,
                &name
            )?))
        }
        Request::Match { request } => matching::match_data(&request),
        Request::PreviewRequirements {
            source,
            name,
            input_json,
            fixture_review_json,
            fixture,
            edits,
        } => {
            // This is a separate proposal on the unchanged chart. Keep the
            // original packet and its native rule identity as the guard.
            let mut packet: expectation::FixtureReview = serde_json::from_str(&fixture_review_json)
                .map_err(|e| Diagnostic::new("E_FIXTURE_REVIEW", e.to_string()).at(&name))?;
            let (entry, _) = session::checked(&source)?;
            let review = |candidate: &expectation::FixtureReview| {
                expectation::review(&entry.program, &name, &input_json, candidate)
            };
            let before = review(&packet)?;
            let index = packet
                .fixtures
                .iter()
                .position(|f| f.name == fixture)
                .ok_or_else(|| {
                    Diagnostic::new(
                        "E_FIXTURE_REVIEW",
                        "expected an available fixture of this chart",
                    )
                    .at(&fixture)
                })?;
            let selected = &mut packet.fixtures[index];
            let fields = expectation::fields::describe(&selected.expected, &selected.rule_id);
            let mut output = json!({
                "scope":before.scope, "fixture":fixture,"definition": entry.report.facts[&name].id,
                "base_rule": selected.rule_id, "fields":fields, "native_only":selected.native_only,
                "context_id":selected.context_id,
                "before":before.fixtures[index],"after":null,
            });
            if edits.is_empty() {
                // Send canonical JSON text for each leaf, so JavaScript need
                // not round a large integer or erase the sign of a zero.
                let context = expectation::context::portable(&selected.expected)
                    .into_iter()
                    .map(|(path, value)| (path, Value::String(value.to_string())))
                    .collect();
                output["context_values"] = Value::Object(context);
            } else {
                expectation::fields::edit(&mut selected.expected, &selected.rule_id, &edits)?;
                let candidate = expectation::FixtureReview::new(
                    &name,
                    &packet.data_id,
                    packet.fixtures,
                    packet.unavailable,
                );
                let after = review(&candidate)?;
                let outcome = &after.fixtures[index];
                // An edited portable subset cannot determine the new identity
                // of the complete native rule, which can have other assertions.
                output["after"] = json!({"status":outcome.status,"diagnostic":outcome.diagnostic});
            }
            Ok(output)
        }
        Request::ReviewFixtures {
            source,
            name,
            input_json,
            fixture_review_json,
        } => {
            // Keep integers, signed zero and original float encodings out of a
            // lossy JavaScript parse/stringify cycle.
            let packet: expectation::FixtureReview = serde_json::from_str(&fixture_review_json)
                .map_err(|e| Diagnostic::new("E_FIXTURE_REVIEW", e.to_string()).at(&name))?;
            let (entry, _) = session::checked(&source)?;
            Ok(json!(expectation::review(
                &entry.program,
                &name,
                &input_json,
                &packet
            )?))
        }
        Request::EvaluatePair {
            source,
            name,
            fixture_json,
        } => {
            // The raw native JSON string preserves signed zero, floating
            // literals and integer words outside JS's exact number range.
            let fixture: pair::ComparisonFixture = serde_json::from_str(&fixture_json)
                .map_err(|e| Diagnostic::new("E_COMPARE_FIXTURE", e.to_string()).at(&name))?;
            let (entry, _) = session::checked(&source)?;
            let (evidence, comparison) =
                pair::evaluate(&entry.program, &entry.report, &name, &fixture)?;
            Ok(
                json!({"checker":&*viz_lang_compiler::CHECKER,"evidence":evidence,"comparison":comparison,
                "datasets":fixture.datasets}),
            )
        }
        Request::Compare { source, spec } => {
            let (entry, _) = session::checked(&source)?;
            Ok(json!(compare::compare(
                &entry.program,
                &entry.report,
                &spec
            )?))
        }
        Request::Finish {
            source,
            name,
            labels,
            counts,
        } => prepare::finish(&source, &name, labels, counts, &b.words),
        Request::ReviewArrow { before, after, key } => Ok(json!(
            arrow_revision::review_arrow_snapshots_with_key(&before, &after, key.as_deref())?
        )),
        Request::BrushEndpoint {
            brush,
            endpoint,
            value,
        } => Ok(json!(brush_endpoint(&brush, endpoint, value)?)),
        Request::BrushStep {
            brush,
            endpoint,
            steps,
        } => Ok(json!(brush_step(&brush, endpoint, steps)?)),
        Request::AlignTime { source, request } => {
            if b.input.len() > time_alignment::MAX_REQUEST_BYTES {
                return Err(
                    Diagnostic::new("E_TIME_ALIGNMENT", "input exceeds the byte budget")
                        .details(json!({"limit":time_alignment::MAX_REQUEST_BYTES})),
                );
            }
            let (entry, _) = session::checked(&source)?;
            Ok(json!(time_alignment::align_checked(&entry, &request)?))
        }
        Request::ReviewData { before, after } => {
            Ok(json!(data_revision::review_data(&before, &after)?))
        }
        Request::SnapshotData { input } => input.editor_data(),
        Request::Prepare {
            ipc,
            block,
            data,
            receipts,
            dispatch,
            retain,
        } => prepare::prepare(
            data,
            &receipts,
            dispatch,
            ipc.map(|id| {
                b.streams
                    .get(&id)
                    .map(Vec::as_slice)
                    .ok_or_else(|| Diagnostic::new("E_ARROW", "unknown stream"))
            })
            .transpose()?,
            &mut b.words,
            retain,
            block
                .map(|desc| {
                    let dense = b.blocks.get_mut(&desc.id).ok_or_else(|| {
                        Diagnostic::new("E_DENSE", "unknown or closed dense input")
                    })?;
                    Ok::<_, Diagnostic>((desc, dense))
                })
                .transpose()?,
        ),
        Request::LayoutTable {
            source,
            name,
            block,
            width,
            height,
        } => {
            let dense = b
                .blocks
                .get(&block.id)
                .ok_or_else(|| Diagnostic::new("E_DENSE", "unknown or closed dense input"))?;
            let (chart, execution) = prepare::reference_table(&source, name, dense, &block)?;
            let charge = b.layout_charge(&chart)?;
            b.scene = chart.layout_with_domains(width, height, None)?;
            let mut descriptor = json!({"kind":chart.kind,"title":chart.title,"axes":chart.axes,"bins":chart.bins,
                "facet_count":chart.facets.len(),"has_uncertainty":chart.uncertainty.is_some(),
                "series":chart.series.iter().map(|s|json!({"name":s.name,"color":s.color,"slots":s.points.len()})).collect::<Vec<_>>()});
            if let Some(interaction) = &chart.interaction {
                descriptor["interaction"] = json!(interaction);
            }
            // A sampled reference line needs its exact interval at inspection
            // time. Send the aligned slots once. Gaps use a non-finite sentinel
            // outside the checked domain and reappear as null in the JS API.
            if execution.get("sampling").is_some_and(Value::is_object)
                && let Some(bounds) = &chart.uncertainty
            {
                if packed {
                    b.sampled_bands.clear();
                    b.sampled_bands
                        .extend(bounds.iter().map(|b| b.unwrap_or([f64::NAN; 2])));
                    descriptor["band_records"] =
                        json!([b.sampled_bands.as_ptr() as usize, bounds.len()]);
                } else {
                    descriptor["uncertainty"] = json!(bounds);
                }
            }
            let id = b.store_layout(chart, None, charge);
            let mut reply = scene_reply(b, Some(id), packed);
            reply["execution"] = execution;
            reply["descriptor"] = descriptor;
            Ok(reply)
        }
        Request::Relayout { id, width, height } => {
            let held = b
                .layouts
                .get(&id)
                .ok_or_else(|| Diagnostic::new("E_LAYOUT_HANDLE", "unknown or closed layout"))?;
            b.scene = held
                .chart
                .layout_with_domains(width, height, held.domains)?;
            Ok(scene_reply(b, None, packed))
        }
        Request::Layout {
            retain,
            ranges,
            domains,
            chart,
            width,
            height,
        } => {
            if ranges.is_some() && chart.interaction.is_some() {
                return Err(Diagnostic::new(
                    "E_INTERACTION",
                    "interactions require a materialized reference chart",
                ));
            }
            if retain && ranges.is_some() {
                return Err(Diagnostic::new(
                    "E_LAYOUT",
                    "resident axes do not own reference chart coordinates",
                ));
            }
            let charge = retain.then(|| b.layout_charge(&chart)).transpose()?;
            b.scene = if ranges.is_some() && domains.is_some() {
                return Err(Diagnostic::new(
                    "E_LAYOUT",
                    "choose resident axes or fixed comparison domains",
                ));
            } else if let Some(r) = ranges {
                if chart
                    .interaction
                    .as_ref()
                    .is_some_and(|spec| spec.brush.is_some())
                {
                    return Err(Diagnostic::new(
                        "E_INTERACTION",
                        "brush requires a materialized line or scatter layout",
                    ));
                }
                if chart
                    .interaction
                    .as_ref()
                    .is_some_and(|spec| !spec.guides.is_empty())
                {
                    return Err(Diagnostic::new(
                        "E_INTERACTION",
                        "guides require a materialized line or scatter layout",
                    ));
                }
                if r.iter()
                    .any(|[lo, hi]| !lo.is_finite() || !hi.is_finite() || lo > hi)
                {
                    return Err(Diagnostic::new(
                        "E_LAYOUT",
                        "expected ordered, finite resident axis ranges",
                    ));
                }
                if chart.kind.spatial() {
                    space::axes_only(&chart, r)
                } else {
                    trace_axes::axes(&chart, width, height, r)
                }
            } else {
                chart.layout_with_domains(width, height, domains)?
            };
            let handle = charge.map(|bytes| b.store_layout(chart, domains, bytes));
            Ok(scene_reply(b, handle, packed))
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn execute() -> usize {
    execute_request(false)
}

/// The existing JSON ABI remains available through execute(). Typed hosts
/// use this entry point for layout and contour segments, retaining the same request grammar.
#[unsafe(no_mangle)]
pub extern "C" fn execute_packed() -> usize {
    execute_request(true)
}

fn execute_request(packed: bool) -> usize {
    BUFFERS.with_borrow_mut(|b| {
        if !b.last_query.is_empty() && b.input == b.last_query {
            return b.metadata.as_ptr() as usize;
        }
        b.last_query.clear();
        let request = serde_json::from_slice(&b.input)
            .map_err(|e| Diagnostic::new("E_REQUEST", e.to_string()));
        let query = matches!(
            &request,
            Ok(Request::Ir { .. }
                | Request::Graph { .. }
                | Request::GraphFlow { .. }
                | Request::ProjectionDensity { .. }
                | Request::HistogramChart { .. }
                | Request::Fields { .. }
                | Request::Closure { .. }
                | Request::VolumeShader { .. }
                | Request::FlowField { .. }
                | Request::Catalog)
        );
        let analyze = matches!(&request, Ok(Request::Analyze { .. }));
        #[derive(Serialize)]
        #[serde(rename_all = "lowercase")]
        enum Reply {
            Ok(Value),
            Error(Diagnostic),
        }
        let reply = match request.and_then(|r| compute(b, r, packed)) {
            Ok(v) => {
                // The first analysis reports fresh checks. Only subsequent
                // checks on this exact source should return the warm report.
                if b.input.len() <= 64 * 1024 && (query || (analyze && v["cache_hit"] == true)) {
                    b.last_query.extend_from_slice(&b.input);
                }
                Reply::Ok(v)
            }
            Err(e) => Reply::Error(e),
        };
        b.metadata.clear();
        serde_json::to_writer(&mut b.metadata, &reply).unwrap();
        b.metadata.as_ptr() as usize
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn response_len() -> usize {
    BUFFERS.with_borrow(|b| b.metadata.len())
}

/// Write one chunk here, then process it through arrow_stream_step.
#[unsafe(no_mangle)]
pub extern "C" fn arrow_stream_reserve(id: u32, bytes: usize) -> usize {
    BUFFERS.with_borrow_mut(|b| b.arrow_streams.reserve(id, bytes))
}

// Stream handles keep concurrent async GPU submissions independent. A caller
// writes directly to the returned range before making any other Wasm call.
const IPC_LIMIT: usize = 128 * 1024 * 1024;
#[unsafe(no_mangle)]
pub extern "C" fn ipc_open() -> u32 {
    BUFFERS.with_borrow_mut(|b| {
        if b.streams.len() >= 32 {
            return 0;
        }
        b.next = b.next.wrapping_add(1).max(1);
        b.streams.insert(b.next, Vec::new());
        b.next
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn ipc_append(id: u32, n: usize) -> usize {
    BUFFERS.with_borrow_mut(|b| {
        if n.saturating_add(b.streams.values().map(Vec::len).sum()) > IPC_LIMIT {
            return 0;
        }
        let Some(bytes) = b.streams.get_mut(&id) else {
            return 0;
        };
        let pos = bytes.len();
        if bytes.try_reserve(n).is_err() {
            return 0;
        }
        bytes.resize(pos + n, 0);
        bytes[pos..].as_mut_ptr() as usize
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn ipc_close(id: u32) {
    BUFFERS.with_borrow_mut(|b| {
        b.streams.remove(&id);
    });
}
#[unsafe(no_mangle)]
pub extern "C" fn result_words(n: usize) -> usize {
    BUFFERS.with_borrow_mut(|b| {
        if n > viz_lang_compiler::webgpu::MAX_PAIRS * 16 * 4 {
            return 0;
        }
        b.words.resize(n, 0);
        b.words.as_mut_ptr() as usize
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn arrow_export_close() {
    BUFFERS.with_borrow_mut(|b| b.arrow_output = Vec::new());
}

/// Dense rows are copied once into stable Wasm-owned typed storage. A
/// separate handle per table keeps overlapping requests independent.
#[unsafe(no_mangle)]
pub extern "C" fn dense_open(n: usize) -> u32 {
    BUFFERS.with_borrow_mut(|b| {
        let total = b.blocks.values().map(|v| v.words.len()).sum::<usize>();
        if n == 0 || b.blocks.len() >= 32 || total.saturating_add(n) > IPC_LIMIT / 4 {
            return 0;
        }
        let mut block = prepare::Dense::default();
        if block.words.try_reserve_exact(n).is_err() {
            return 0;
        }
        block.words.resize(n, 0);
        b.next = b.next.wrapping_add(1).max(1);
        b.blocks.insert(b.next, block);
        b.next
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn dense_ptr(id: u32) -> usize {
    BUFFERS.with_borrow_mut(|b| {
        b.blocks
            .get_mut(&id)
            .map(|x| x.words.as_mut_ptr() as usize)
            .unwrap_or(0)
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn dense_close(id: u32) {
    BUFFERS.with_borrow_mut(|b| {
        b.blocks.remove(&id);
    })
}
