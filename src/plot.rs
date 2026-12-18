//! CLI data ingestion and evidence for one concrete chart projection.
//! Layout runs for both output modes, including validation of chart-specific data.
use super::{io_error, json_error, source};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use viz_lang::{
    Snapshot,
    prove::{ProofReport, chart_gate},
};
use viz_lang_compiler::{CHECKER, Diagnostic, Fact, Program, VizResult, parse, verify};
use viz_runtime::input::Frame;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Data {
    pub rows: Vec<Value>,
    #[serde(default)]
    pub categories: Vec<String>,
}

pub(crate) fn dataset(text: &str) -> VizResult<Data> {
    let decoded = if text.trim_start().starts_with('[') {
        serde_json::from_str(text).map(|rows| Data {
            rows,
            categories: Vec::new(),
        })
    } else {
        serde_json::from_str(text)
    };
    decoded.map_err(|e| {
        if e.is_data() {
            Diagnostic::new("E_DATA", e.to_string()).hint(
                "Use a JSON array of rows or an object with rows and optional string categories",
            )
        } else {
            json_error(e)
        }
    })
}

/// Preserve the bytes of Arrow files and streams. Data never takes a JSON
/// round trip before a native dispatch or when embedded in a web chart.
pub enum Input {
    Json(Data),
    Arrow(Vec<u8>),
}
impl Input {
    pub fn load(path: &str) -> VizResult<Self> {
        let bytes = if path == "-" {
            let mut v = Vec::new();
            std::io::stdin().read_to_end(&mut v).map_err(io_error)?;
            v
        } else {
            std::fs::read(path).map_err(io_error)?
        };
        if bytes.starts_with(b"ARROW1")
            || bytes.starts_with(&[255; 4])
            || path.ends_with(".arrow")
            || path.ends_with(".arrows")
            || path.ends_with(".ipc")
        {
            Ok(Self::Arrow(bytes))
        } else {
            let text = std::str::from_utf8(&bytes).map_err(|_| {
                Diagnostic::new("E_DATA", "expected JSON or an Arrow IPC stream or file")
            })?;
            Ok(Self::Json(dataset(text)?))
        }
    }
    pub fn frame<'a>(&'a self, def: &viz_lang_compiler::Def) -> VizResult<Frame<'a>> {
        match self {
            Self::Json(d) => Frame::json(def, &d.rows),
            Self::Arrow(b) => Frame::arrow(def, b),
        }
    }
    pub fn categories(&self) -> Vec<String> {
        match self {
            Self::Json(d) => d.categories.clone(),
            Self::Arrow(_) => Vec::new(),
        }
    }
    /// The input as given: JSON rows with their own categories, or the exact
    /// Arrow bytes. A grouped chart draws group names and a missing-drop chart
    /// draws only retained rows' categories; neither may reach this identity,
    /// which Studio snapshots, web exports, reviews and review_data also pin.
    pub fn identity(&self) -> String {
        match self {
            Self::Json(d) => viz_runtime::expectation::dataset_id(&d.rows, &d.categories),
            Self::Arrow(bytes) => format!("{:x}", Sha256::digest(bytes)),
        }
    }
}

pub fn file(path: &str, name: &str, data: &str, full: bool) -> VizResult<Value> {
    if path == "-" && data == "-" {
        return Err(
            Diagnostic::new("E_USAGE", "source and data cannot both use stdin")
                .hint("Give one input a file path and pass the other with -"),
        );
    }
    let program = parse(&source(path)?)?;
    let report = verify(&program)?;
    let proofs = chart_gate(&program, &report.facts, &())?;
    describe(&program, &report.facts, proofs, None, name, data, full)
}

pub fn stored(
    snapshot: &Snapshot,
    proofs: ProofReport,
    name: &str,
    data: &str,
    full: bool,
) -> VizResult<Value> {
    describe(
        &snapshot.program,
        &snapshot.facts,
        proofs,
        Some(snapshot.revision),
        name,
        data,
        full,
    )
}

// Follow the statically reachable graph, including guards and contracts.
// Builtins are determined by the checker fingerprint and have no graph edges.
fn dependencies<'a>(facts: &'a BTreeMap<String, Fact>, name: &str) -> BTreeMap<&'a str, &'a str> {
    let mut edges = BTreeMap::new();
    let mut pending: Vec<_> = facts[name].calls.iter().collect();
    while let Some(target) = pending.pop() {
        let fact = &facts[target];
        if edges.insert(target.as_str(), fact.id.as_str()).is_none() {
            pending.extend(&fact.calls);
        }
    }
    edges
}

fn describe(
    program: &Program,
    facts: &BTreeMap<String, Fact>,
    mut proofs: ProofReport,
    revision: Option<i64>,
    name: &str,
    path: &str,
    full: bool,
) -> VizResult<Value> {
    let input = Input::load(path).map_err(|e| e.at(name))?;
    let def = program
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such chart").at(name))?;
    let frame = input.frame(def)?;
    let rows = frame.count;
    let metadata = frame.metadata.clone();
    let table = frame.reference(def)?;
    let categories = input.categories();
    let (chart, sampling) =
        viz_runtime::bind_table_with_sampling(program, name, &table, categories)?;
    let scene = chart.layout(960., 560.).map_err(|e| e.at(name))?;
    if full {
        return serde_json::to_value(chart).map_err(json_error);
    }
    let data_hash = input.identity();
    let columns: Vec<_> = program[name]
        .params
        .iter()
        .map(|p| json!({"name":p.name,"type":p.ty.to_string()}))
        .collect();
    let series: Vec<_> = chart
        .series
        .iter()
        .map(|s| {
            let submitted = s.points.len();
            let plotted = s.points.iter().flatten().count();
            json!({
                "name": s.name,
                "submitted": submitted,
                "plotted": plotted,
                "omitted": submitted - plotted
            })
        })
        .collect();
    // Acceptance covers the program. The chart summary reports just the
    // dependencies feeding the requested chart.
    let active = dependencies(facts, name);
    proofs.proved.retain(|n, _| active.contains_key(n.as_str()));
    proofs
        .checked_only
        .retain(|n| active.contains_key(n.as_str()));
    if proofs.proved.is_empty() {
        proofs.model = None;
        proofs.solver = None;
    }
    let mut summary = json!({
        "name":name,
        "id":facts[name].id,
        "kind":chart.kind,
        "title":chart.title,
        "columns":columns,
        "data_hash":data_hash,
        "input":metadata,"table":{"input_rows":rows,"retained_rows":table.retained.len(),"dropped_rows":table.dropped,
                 "output_rows":table.rows.len(),"group_counts":table.counts,"groups":table.categories},
        "series":series,
        "ranges":scene.ranges,
        "geometry":{
            "viewport":[960,560],
            "spatial":scene.spatial,
            "triangles":scene.triangles.len()/12,
            "lines":scene.lines.len()/8,
            "dots":scene.dots.len()/5,
            "hits":scene.hits.len(),
            "labels":scene.labels.len(),
        },
        "dependencies":active,
        "proofs":proofs,
        "evidence":{
            "checker":&*CHECKER,
            "scope":["checked_definitions","finite_laws","supplied_rows","layout"],
            "floating_point":"runtime",
            "rendered":false,
            "data_cached":false,
        }
    });
    if let Some(keys) = &chart.selection_keys {
        summary["selection_keys"] =
            json!({"column":keys.column,"kind":keys.kind,"slots":keys.values.len(),"unique":true});
    }
    if let Some(timeline) = chart.timeline_summary()? {
        summary["timeline"] = json!(timeline);
    }
    if let Some(interaction) = chart.interaction {
        summary["interaction"] = json!(interaction);
        summary["geometry"]["callouts"] = json!(scene.callouts);
    }
    if !scene.guides.is_empty() {
        summary["geometry"]["guides"] = json!(scene.guides);
    }
    if let Some(diagram) = scene.diagram {
        summary["diagram"] = json!(diagram);
    }
    if let Some(sampling) = sampling {
        summary["sampling"] = json!(sampling);
    }
    if let Some(revision) = revision {
        summary["revision"] = json!(revision);
    }
    Ok(summary)
}
