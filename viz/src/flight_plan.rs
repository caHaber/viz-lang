//! Reproduce a local telemetry sample and the typed chart derived from its rows.
use crate::flight::{FlightFrame, FlightProjection, check_flight_scene};
use serde::Deserialize;
use serde_json::{Value, json};
use viz_lang_compiler::{
    Body, CHECKER, Diagnostic, Missing, Type, VizResult, hash, parse, verify, visual_graph,
};

pub const MAX_SPEC_BYTES: usize = 16_384;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Study {
    chart: FlightProjection,
    elapsed: f64,
    expected_frame: Option<FlightFrame>,
    expected_identity: Option<String>,
}

/// The original JSON strings carry f64 and signed-zero identities across hosts.
/// A reply's request can be resubmitted with the original scene to check drift.
pub fn flight_plan(raw: &str, spec_json: &str) -> VizResult<Value> {
    if spec_json.len() > MAX_SPEC_BYTES {
        return Err(Diagnostic::new("E_FLIGHT", "flight plan exceeds 16 KiB"));
    }
    let study: Study = serde_json::from_str(spec_json)
        .map_err(|e| Diagnostic::new("E_FLIGHT", format!("invalid flight plan: {e}")))?;
    let scene = check_flight_scene(raw, study.expected_frame.as_ref())?;
    let sample_id = scene.sample_request_id(study.elapsed)?;
    let projection_id = scene.projection_request_id(study.chart);
    let source = match study.chart {
        FlightProjection::CoastalSpeed => include_str!("../examples/coastal_speed.viz"),
        FlightProjection::BasinPath => include_str!("../examples/basin_path.viz"),
    };
    let program = parse(source)?;
    let report = verify(&program)?;
    let table = scene.project(study.chart);
    let invalid = || {
        Diagnostic::new(
            "E_FLIGHT_CHART",
            "flight table does not match the checked chart schema, units or row policy",
        )
    };
    let def = program.get(table.chart).ok_or_else(invalid)?;
    let Body::Chart(plot) = &def.body else {
        return Err(invalid());
    };
    let units = plot.units.as_ref().ok_or_else(invalid)?;
    if plot.missing != Missing::Reject
        || plot.summary.is_some()
        || def.params.len() != table.columns.len()
        || def
            .params
            .iter()
            .zip(table.columns)
            .any(|(p, c)| p.name != c.name || p.ty != Type::F64)
        || table.columns.iter().enumerate().any(|(i, c)| {
            let axis = if study.chart == FlightProjection::CoastalSpeed {
                i.min(1)
            } else {
                i
            };
            units[axis] != c.unit
        })
    {
        return Err(invalid());
    }
    let sample = scene.sample(study.elapsed)?;
    let rows: Vec<_> = table.rows.iter().map(|row| json!(row)).collect();
    let bound = crate::bind_checked(&program, table.chart, &rows, vec![])?;
    if bound
        .series
        .iter()
        .any(|s| s.points.len() != rows.len() || s.points.iter().any(Option::is_none))
    {
        return Err(invalid());
    }
    let reference_hash = hash(&bound);
    let definition = &report.facts[table.chart].id;
    let implementation = env!("VIZ_FLIGHT_IMPLEMENTATION");
    let identity = hash(&(
        "viz-lang:flight-plan@1",
        CHECKER.as_str(),
        implementation,
        definition,
        &sample_id,
        &projection_id,
        &reference_hash,
    ));
    if let Some(expected) = &study.expected_identity
        && expected != &identity
    {
        return Err(Diagnostic::new("E_FLIGHT_STALE", "the flight plan changed")
            .details(json!({"expected":expected, "actual":identity})));
    }
    let graph = visual_graph(&program, &report.facts, table.chart)?;
    let request = json!({"chart": study.chart, "elapsed":study.elapsed,
        "expected_frame":study.expected_frame, "expected_identity":identity});
    Ok(json!({
        "format":"viz-lang:flight-plan@1", "checker":CHECKER.as_str(), "implementation":implementation,
        "identity":identity, "request":request, "request_json":request.to_string(),
        "metadata":scene.metadata(), "input_bytes":raw.len(),
        "sample":{"request_id":sample_id, "values":sample, "vertical_unit":"m/s"},
        "table":table, "chart":{"name":table.chart, "definition":definition, "source":source,
            "units":units, "series":bound.series.iter().map(|s| &s.name).collect::<Vec<_>>(),
            "points_per_series":rows.len(), "reference_hash":reference_hash,
            "dependencies":graph.dependency_groups}
    }))
}
