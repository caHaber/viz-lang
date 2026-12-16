//! Definition-level linking. Every imported chart and its transitive closure
//! uses the ordinary parser, checker, graph, policy and target compiler.
use crate::*;

pub const MODULES: [(&str, &str); 7] = [
    ("links", include_str!("../std/links.viz")),
    ("stats", include_str!("../std/stats.viz")),
    ("viz", include_str!("../std/viz.viz")),
    ("geometry", include_str!("../std/geometry.viz")),
    ("flow", include_str!("../std/flow.viz")),
    ("charts", include_str!("../std/charts.viz")),
    ("compiler", include_str!("../std/compiler.viz")),
];

// Library text is fixed for the life of this process. Parse each bundled
// module at most once per process, and clone only the requested closure.
// User definitions, verification and target evidence are never shared here.
type Module = (Program, BTreeSet<String>);

fn module_program(module: &str) -> VizResult<&'static Module> {
    use std::sync::OnceLock;
    static PARSED: [OnceLock<VizResult<Module>>; MODULES.len()] =
        [const { OnceLock::new() }; MODULES.len()];
    let index = MODULES
        .iter()
        .position(|(m, _)| *m == module)
        .ok_or_else(|| {
            Diagnostic::new(
                "E_IMPORT",
                format!("unknown standard library module std::{module}"),
            )
        })?;
    PARSED[index]
        .get_or_init(|| crate::syntax::parse_with_imports(MODULES[index].1))
        .as_ref()
        .map_err(Clone::clone)
}

pub fn linked(module: &str, name: &str) -> VizResult<Program> {
    let (p, imports) = module_program(module)?;
    if imports.contains(name) || !p.contains_key(name) {
        let kind = if module == "charts" {
            "chart"
        } else {
            "definition"
        };
        return Err(Diagnostic::new(
            "E_IMPORT",
            format!("unknown standard {kind} std::{module}::{name}"),
        ));
    }
    closure(p, name)
}

pub fn closure(p: &Program, name: &str) -> VizResult<Program> {
    let mut todo = vec![name.to_owned()];
    let mut linked = Program::new();
    while let Some(n) = todo.pop() {
        if linked.contains_key(&n) {
            continue;
        }
        let d = p
            .get(&n)
            .ok_or_else(|| Diagnostic::new("E_IMPORT", format!("unknown definition {n}")))?;
        todo.extend(d.calls());
        linked.insert(n, d.clone());
    }
    Ok(linked)
}

pub const CARTESIAN_TICK_SYMBOL: &str = "cartesian_tick_step";

/// Bundled operations used by the reference geometry and optional CPU axis
/// overlays. These are independent of same-named functions in a user project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutOp {
    AxisFraction,
    HistogramSlot,
    CartesianStep,
    SpatialStep,
    CartesianDomain,
    SpatialDomain,
}

impl LayoutOp {
    pub const ALL: [Self; 6] = [
        Self::AxisFraction,
        Self::HistogramSlot,
        Self::CartesianStep,
        Self::SpatialStep,
        Self::CartesianDomain,
        Self::SpatialDomain,
    ];

    pub fn for_mark(kind: Kind) -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(move |op| match op {
            Self::AxisFraction => kind != Kind::Donut && !kind.diagram(),
            Self::HistogramSlot => kind == Kind::Histogram,
            Self::CartesianStep | Self::CartesianDomain => kind.uses_cartesian_ticks(),
            Self::SpatialStep | Self::SpatialDomain => kind.spatial(),
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::AxisFraction => "axis_fraction",
            Self::HistogramSlot => "histogram_slot",
            Self::CartesianStep => CARTESIAN_TICK_SYMBOL,
            Self::SpatialStep => "spatial_tick_step",
            Self::CartesianDomain => "cartesian_domain_endpoint",
            Self::SpatialDomain => "spatial_domain_endpoint",
        }
    }

    pub fn module(self) -> &'static str {
        match self {
            Self::AxisFraction | Self::CartesianDomain | Self::SpatialDomain => "viz",
            _ => "stats",
        }
    }

    pub fn qualified(self) -> String {
        format!("std::{}::{}", self.module(), self.name())
    }

    pub fn node_id(self) -> &'static str {
        match self {
            Self::AxisFraction => "backend/axis_fraction",
            Self::HistogramSlot => "backend/histogram_slot",
            Self::CartesianStep | Self::SpatialStep => "backend/layout_ticks",
            Self::CartesianDomain | Self::SpatialDomain => "backend/layout_domain",
        }
    }

    pub fn fact(self) -> VizResult<&'static Fact> {
        static FACTS: std::sync::OnceLock<VizResult<BTreeMap<String, Fact>>> =
            std::sync::OnceLock::new();
        let facts = FACTS
            .get_or_init(|| Ok(verify(&layout_program()?)?.facts))
            .as_ref()
            .map_err(Clone::clone)?;
        facts.get(self.name()).ok_or_else(|| {
            Diagnostic::new(
                "E_IMPORT",
                format!("missing checked layout operation {}", self.qualified()),
            )
        })
    }
}

/// Resolve only the operations the host embeds, including their dependencies.
pub fn layout_program() -> VizResult<Program> {
    let mut program = Program::new();
    for op in LayoutOp::ALL {
        for (name, def) in linked(op.module(), op.name())? {
            if let Some(existing) = program.insert(name.clone(), def.clone())
                && existing != def
            {
                return Err(Diagnostic::new(
                    "E_IMPORT",
                    format!("conflicting layout definitions of {name}"),
                ));
            }
        }
    }
    Ok(program)
}

pub fn cartesian_tick_fact() -> VizResult<&'static Fact> {
    LayoutOp::CartesianStep.fact()
}

const TYPE7_SYMBOL: &str = "type7_interpolate";
pub(crate) const TYPE7_QUALIFIED: &str = "std::stats::type7_interpolate";
const SD_SYMBOL: &str = "sample_sd_from_norm";
pub(crate) const SD_QUALIFIED: &str = "std::stats::sample_sd_from_norm";
const SE_SYMBOL: &str = "sample_se_from_norm";
pub(crate) const SE_QUALIFIED: &str = "std::stats::sample_se_from_norm";
pub(crate) const DEVIATION_IMPLEMENTATION: &str = "viz-lang:reference-deviation@1";

pub(crate) const EXTREMA_IMPLEMENTATION: &str = "viz-lang:extrema-fold@1";
pub(crate) const EXTREMA: [(Statistic, &str, &str); 2] = [
    (
        Statistic::Min,
        "std::stats::minimum_pair",
        "summary/minimum_pair",
    ),
    (
        Statistic::Max,
        "std::stats::maximum_pair",
        "summary/maximum_pair",
    ),
];

pub(crate) fn extremum_definition(
    kind: Statistic,
) -> VizResult<(&'static str, &'static (Program, Fact))> {
    static MIN: std::sync::OnceLock<VizResult<(Program, Fact)>> = std::sync::OnceLock::new();
    static MAX: std::sync::OnceLock<VizResult<(Program, Fact)>> = std::sync::OnceLock::new();
    let (cache, symbol) = match kind {
        Statistic::Min => (&MIN, "minimum_pair"),
        Statistic::Max => (&MAX, "maximum_pair"),
        _ => unreachable!("extremum combiners serve min and max"),
    };
    Ok((symbol, checked_statistic(cache, symbol)?))
}

/// Only helpers consumed by the reduction shader participate in its key.
pub fn device_reduction_helpers(def: &Def) -> VizResult<BTreeMap<String, String>> {
    if let Body::Chart(plot) = &def.body
        && plot.gpu
        && let Some(summary) = &plot.summary
    {
        return reduction_helpers(summary);
    }
    Ok(BTreeMap::new())
}

pub(crate) fn reduction_helpers(summary: &Summary) -> VizResult<BTreeMap<String, String>> {
    let mut helpers = BTreeMap::new();
    for (kind, name, _) in EXTREMA {
        if summary.aggregates.iter().any(|a| a.kind == kind) {
            let (_, (_, fact)) = extremum_definition(kind)?;
            helpers.insert(name.into(), fact.id.clone());
        }
    }
    Ok(helpers)
}

fn type7_definition() -> VizResult<&'static (Program, Fact)> {
    static CHECKED: std::sync::OnceLock<VizResult<(Program, Fact)>> = std::sync::OnceLock::new();
    checked_statistic(&CHECKED, TYPE7_SYMBOL)
}

fn checked_statistic(
    cache: &'static std::sync::OnceLock<VizResult<(Program, Fact)>>,
    symbol: &str,
) -> VizResult<&'static (Program, Fact)> {
    cache
        .get_or_init(|| {
            let program = linked("stats", symbol)?;
            let fact = verify(&program)?.facts.remove(symbol).ok_or_else(|| {
                Diagnostic::new("E_SUMMARY", format!("missing checked statistic {symbol}"))
            })?;
            Ok((program, fact))
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn deviation_definition(kind: Statistic) -> VizResult<(&'static str, &'static (Program, Fact))> {
    static SD: std::sync::OnceLock<VizResult<(Program, Fact)>> = std::sync::OnceLock::new();
    static SE: std::sync::OnceLock<VizResult<(Program, Fact)>> = std::sync::OnceLock::new();
    let (cache, symbol) = match kind {
        Statistic::Sd => (&SD, SD_SYMBOL),
        Statistic::Se => (&SE, SE_SYMBOL),
        _ => unreachable!("deviation finalizers serve sd and se"),
    };
    Ok((symbol, checked_statistic(cache, symbol)?))
}

pub(crate) fn deviation_id(kind: Statistic) -> VizResult<&'static str> {
    deviation_definition(kind).map(|(_, (_, fact))| fact.id.as_str())
}

pub(crate) fn deviation_from_norm(
    kind: Statistic,
    norm: f64,
    n: f64,
    squared: bool,
) -> VizResult<f64> {
    let (symbol, (program, _)) = deviation_definition(kind)?;
    run(program, symbol, vec![norm.into(), n.into(), squared.into()])?
        .as_f64()
        .ok_or_else(|| Diagnostic::new("E_SUMMARY", "sample deviation must return a finite number"))
}

/// Checked bundled data operations that can affect reference chart results.
pub fn reference_data_helpers(plot: &Plot) -> VizResult<BTreeMap<String, String>> {
    let mut helpers = BTreeMap::new();
    if let Some(summary) = &plot.summary {
        helpers.extend(reduction_helpers(summary)?);
        if summary
            .aggregates
            .iter()
            .any(|aggregate| aggregate.kind.probability().is_some())
        {
            let (_, fact) = type7_definition()?;
            helpers.insert(TYPE7_QUALIFIED.into(), fact.id.clone());
        }
        for (kind, name) in [(Statistic::Sd, SD_QUALIFIED), (Statistic::Se, SE_QUALIFIED)] {
            if summary
                .aggregates
                .iter()
                .any(|aggregate| aggregate.kind == kind)
            {
                helpers.insert(name.into(), deviation_id(kind)?.into());
            }
        }
    }
    Ok(helpers)
}

pub(crate) fn type7_id() -> VizResult<&'static str> {
    type7_definition().map(|(_, fact)| fact.id.as_str())
}

pub(crate) fn type7_interpolate(
    lower: f64,
    upper: f64,
    fraction: f64,
    opposite_sign: bool,
) -> VizResult<f64> {
    let (program, _) = type7_definition()?;
    let args = vec![
        lower.into(),
        upper.into(),
        fraction.into(),
        opposite_sign.into(),
    ];
    run(program, TYPE7_SYMBOL, args)?.as_f64().ok_or_else(|| {
        Diagnostic::new(
            "E_SUMMARY",
            "type-7 interpolation must return a finite number",
        )
    })
}

pub fn resolve(module: &str, name: &str) -> VizResult<Def> {
    Ok(linked(module, name)?
        .remove(name)
        .expect("requested definition was linked"))
}

pub fn program() -> VizResult<Program> {
    let mut p = Program::new();
    for (name, _) in MODULES {
        for (n, d) in &module_program(name)?.0 {
            if let Some(other) = p.insert(n.clone(), d.clone())
                && &other != d
            {
                return Err(Diagnostic::new(
                    "E_IMPORT",
                    format!("conflicting standard definitions of {n}"),
                ));
            }
        }
    }
    Ok(p)
}

pub fn catalog() -> VizResult<serde_json::Value> {
    use serde_json::json;
    let p = program()?;
    let report = verify(&p)?;
    let mut entries = Vec::new();
    for (module, _) in MODULES {
        let (definitions, imports) = module_program(module)?;
        for (n, d) in definitions {
            if imports.contains(n) {
                continue;
            }
            let mut targets = vec!["rust", "wasm"];
            if gpu_kernel(&p, &report.facts, n).is_ok() {
                targets.push("webgpu");
            }
            let fact = &report.facts[n];
            let mut entry = json!({"name":n,"module":module,"import":format!("use std::{module}::{n};"),"signature":d.signature(),
                "kind":d.kind(),"source":render_def(d),"linked_source":render(&closure(&p,n)?),"id":fact.id,"calls":fact.calls,
                "requires":d.requires.len(),"ensures":d.ensures.len(),"targets":targets});
            if let Body::Chart(plot) = &d.body {
                entry["mark"] = json!(plot.kind);
                entry["performance"] = json!(plot.performance);
            }
            entry["fields"] = json!(editor::fields(&p, &report.facts, n)?);
            entries.push(entry);
        }
    }
    Ok(
        json!({"definitions":entries,"webgpu":{"abi":webgpu::HOST_MODULE,"workgroup":webgpu::WORKGROUP,
         "max_pairs":webgpu::MAX_PAIRS,"max_gpu_pairs":webgpu::MAX_GPU_PAIRS,"module_section":webgpu::DESCRIPTOR},
         "wasm":{"scalar":["i64","f64","bool"],"bool_encoding":"i32 0 or 1","failure":"trap"}}),
    )
}
