//! Checked CPU speed profiles of one seed in a bundled planar velocity field.
//! Samples are independent of the retained f32 device path.
use crate::flow_seed::FlowSeedRecipe;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::OnceLock;
use viz_lang_compiler::{
    Body, CHECKER, Diagnostic, FlowField, Kind, Missing, Program, Type, VizResult, hash, parse,
    verify,
};

pub const MAX_PROFILE_STEPS: u32 = 1200;
pub const MAX_PROFILE_SEEDS: usize = 65_536;
pub const PROFILE_STEP_SECONDS: f64 = 0.025;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/flow_reference.rs"));
}

const FORMAT: &str = "viz-lang:flow-profile@1";
const FIELD_SOURCE: &str = include_str!("../examples/flow.viz");
const PROFILE_SOURCE: &str = include_str!("../examples/flow_speed.viz");
const CHART: &str = "flow_speed";
const COLUMNS: [&str; 2] = ["elapsed", "speed"];
const UNITS: [&str; 2] = ["s", "m/s"];

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FlowProfileField {
    Gyre,
    Cell,
}

impl FlowProfileField {
    pub fn components(self) -> [&'static str; 2] {
        match self {
            Self::Gyre => ["gyre_u", "gyre_v"],
            Self::Cell => ["cell_u", "cell_v"],
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileRequest {
    pub field: FlowProfileField,
    pub seed: FlowSeedRecipe,
    pub selected_seed: u32,
    pub phase: f64,
    pub steps: u32,
    pub expected_field: Option<String>,
    pub expected_seed_sha256: Option<String>,
    pub expected_identity: Option<String>,
}

struct Checked {
    gyre: FlowField,
    cell: FlowField,
    chart: Program,
    definition: String,
}

fn invalid(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_FLOW_PROFILE", message)
}

fn pin(label: &str, expected: Option<&str>, actual: &str) -> VizResult<()> {
    if let Some(expected) = expected
        && expected != actual
    {
        return Err(
            Diagnostic::new("E_STALE", format!("the flow profile {label} changed"))
                .details(json!({"expected":expected,"actual":actual})),
        );
    }
    Ok(())
}

fn checked() -> VizResult<&'static Checked> {
    static CHECKED: OnceLock<VizResult<Checked>> = OnceLock::new();
    CHECKED
        .get_or_init(|| {
            let fields = parse(FIELD_SOURCE)?;
            let gyre = FlowField::compile(&fields, FlowProfileField::Gyre.components())?;
            let cell = FlowField::compile(&fields, FlowProfileField::Cell.components())?;
            if [gyre.advance_id(), cell.advance_id()] != [generated::ADVANCE_ID; 2]
                || gyre.component_ids() != [generated::GYRE_U_ID, generated::GYRE_V_ID]
                || cell.component_ids() != [generated::CELL_U_ID, generated::CELL_V_ID]
            {
                return Err(invalid(
                    "compiled Flow helper identities differ from the checked source",
                ));
            }
            let chart = parse(PROFILE_SOURCE)?;
            let schema =
                || invalid("the profile chart must preserve elapsed time and instantaneous speed");
            let def = chart.get(CHART).ok_or_else(schema)?;
            let Body::Chart(plot) = &def.body else {
                return Err(schema());
            };
            if chart.len() != 1
                || plot.kind != Kind::Line
                || plot.missing != Missing::Reject
                || plot.summary.is_some()
                || plot.gpu
                || def.params.len() != COLUMNS.len()
                || def
                    .params
                    .iter()
                    .zip(COLUMNS)
                    .any(|(parameter, name)| parameter.name != name || parameter.ty != Type::F64)
                || !plot
                    .units
                    .as_ref()
                    .is_some_and(|units| units[0] == UNITS[0] && units[1] == UNITS[1])
            {
                return Err(schema());
            }
            let definition = verify(&chart)?.facts[CHART].id.clone();
            Ok(Checked {
                gyre,
                cell,
                chart,
                definition,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Reproduce the instantaneous speed and position at every authored tick of
/// one synthetic release, starting at the exact admitted seed position.
pub fn public_profile(request: ProfileRequest) -> VizResult<Value> {
    if !(0.0..=10.0).contains(&request.phase) || request.steps > MAX_PROFILE_STEPS {
        return Err(invalid(
            "choose release phase 0 through 10 s and 0 through 1,200 steps",
        ));
    }
    let seed_count = request.seed.count()?;
    if seed_count > MAX_PROFILE_SEEDS || request.selected_seed as usize >= seed_count {
        return Err(invalid(
            "select an available seed in a recipe of at most 65,536 points",
        ));
    }
    let checked = checked()?;
    let field = match request.field {
        FlowProfileField::Gyre => &checked.gyre,
        FlowProfileField::Cell => &checked.cell,
    };
    pin("field", request.expected_field.as_deref(), field.id())?;
    let seeds = request.seed.seeds()?;
    pin(
        "seed words",
        request.expected_seed_sha256.as_deref(),
        &seeds.sha256,
    )?;
    let seed = seeds.points[request.selected_seed as usize].map(f64::from);
    let components = request.field.components();
    let count = request.steps as usize + 1;
    let mut rows = Vec::with_capacity(count);
    let mut positions = Vec::with_capacity(count);
    let mut point = seed;
    for tick in 0..=request.steps {
        let elapsed = f64::from(tick) * PROFILE_STEP_SECONDS;
        let time = request.phase + elapsed;
        let initial = velocity(request.field, point, time);
        rows.push([elapsed, libm::hypot(initial[0], initial[1])]);
        positions.push(point);
        if tick < request.steps {
            point = midpoint_step(request.field, point, time, initial).0;
        }
    }
    let input = rows.iter().map(|row| json!(row)).collect::<Vec<_>>();
    let bound = crate::bind_checked(&checked.chart, CHART, &input, vec![])?;
    let [series] = bound.series.as_slice() else {
        return Err(invalid("the checked speed profile needs one line series"));
    };
    if series.points.len() != rows.len()
        || series
            .points
            .iter()
            .zip(&rows)
            .any(|(point, [elapsed, speed])| *point != Some([*elapsed, *speed, 0.0]))
    {
        return Err(invalid(
            "the checked speed profile did not retain all samples",
        ));
    }
    let chart_hash = hash(&bound);
    let identity = hash(&(
        FORMAT,
        CHECKER.as_str(),
        request.field,
        field.id(),
        request.seed,
        &seeds.sha256,
        request.selected_seed,
        request.phase.to_bits(),
        request.steps,
        &checked.definition,
        &chart_hash,
        &positions,
    ));
    pin("identity", request.expected_identity.as_deref(), &identity)?;
    let pinned_request = json!({
        "field":request.field,"seed":request.seed,"selected_seed":request.selected_seed,
        "phase":request.phase,"steps":request.steps,"expected_field":field.id(),
        "expected_seed_sha256":seeds.sha256,"expected_identity":identity
    });
    Ok(json!({
        "format":FORMAT,"identity":identity,"checker":CHECKER.as_str(),"field":request.field,
        "field_id":field.id(),"components":components,"field_abi":FlowField::ABI,
        "advance_id":field.advance_id(),"dependency_groups":field.dependency_groups(),
        "seed_sha256":seeds.sha256,"seed_position":seed,"selected_seed":request.selected_seed,"seed_count":seed_count,
        "phase":request.phase,"steps":request.steps,"dt_s":PROFILE_STEP_SECONDS,
        "rows":rows,"positions":positions,"source":PROFILE_SOURCE,"chart":CHART,
        "definition":checked.definition,"chart_hash":chart_hash,"columns":COLUMNS,"units":UNITS,
        "precision":"f64","execution":"checked scalar CPU reference",
        "sampling":"instantaneous velocity at each recorded position and absolute tick",
        "request_json":pinned_request.to_string(),"request":pinned_request
    }))
}

fn velocity(field: FlowProfileField, [x, y]: [f64; 2], time: f64) -> [f64; 2] {
    match field {
        FlowProfileField::Gyre => generated::gyre(x, y, time),
        FlowProfileField::Cell => generated::cell(x, y, time),
    }
}

fn advance(point: [f64; 2], velocity: [f64; 2], step: f64) -> [f64; 2] {
    [
        generated::flow_advance_axis(point[0], velocity[0], step, 2.0),
        generated::flow_advance_axis(point[1], velocity[1], step, 1.0),
    ]
}

fn midpoint_step(
    field: FlowProfileField,
    point: [f64; 2],
    time: f64,
    initial: [f64; 2],
) -> ([f64; 2], [f64; 2]) {
    let half = PROFILE_STEP_SECONDS * 0.5;
    let midpoint = advance(point, initial, half);
    let middle = velocity(field, midpoint, time + half);
    (advance(point, middle, PROFILE_STEP_SECONDS), middle)
}

/// A bounded f64 batch of the bundled field. This lane supplies CPU trail
/// positions and midpoint speeds without one host call per coordinate.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanvasBatch {
    pub field: FlowProfileField,
    pub expected_field: String,
    pub phase: f64,
    pub start_tick: u32,
    pub steps: u32,
    pub positions: Vec<[f64; 2]>,
}

pub const CANVAS_BATCH_WORK: usize = 4096;
pub const CANVAS_BATCH_PARTICLES: usize = 128;

/// Step-major triples of x, y, and midpoint speed after each update.
/// The submitted positions and start tick remain with the caller.
pub fn canvas_batch(mut batch: CanvasBatch, output: &mut Vec<[f64; 3]>) -> VizResult<()> {
    if !(0.0..=10.0).contains(&batch.phase)
        || !(1..=MAX_PROFILE_STEPS).contains(&batch.steps)
        || batch.start_tick.saturating_add(batch.steps) > MAX_PROFILE_STEPS
        || !(1..=CANVAS_BATCH_PARTICLES).contains(&batch.positions.len())
        || batch.steps as usize * batch.positions.len() > CANVAS_BATCH_WORK
        || batch
            .positions
            .iter()
            .any(|[x, y]| !(0.0..=2.0).contains(x) || !(0.0..=1.0).contains(y))
    {
        return Err(invalid(
            "expected a bounded Canvas batch on the released flow plane",
        ));
    }
    let checked = checked()?;
    let field = match batch.field {
        FlowProfileField::Gyre => &checked.gyre,
        FlowProfileField::Cell => &checked.cell,
    };
    pin("field", Some(&batch.expected_field), field.id())?;

    output.clear();
    output.reserve(batch.steps as usize * batch.positions.len());
    for tick in batch.start_tick..batch.start_tick + batch.steps {
        let time = batch.phase + f64::from(tick) * PROFILE_STEP_SECONDS;
        for point in &mut batch.positions {
            let initial = velocity(batch.field, *point, time);
            let (next, middle) = midpoint_step(batch.field, *point, time, initial);
            *point = next;
            output.push([next[0], next[1], libm::hypot(middle[0], middle[1])]);
        }
    }
    Ok(())
}
