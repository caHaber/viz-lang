//! Read the generated gallery index without executing its example metadata.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    path::Path,
};
use viz_lang_compiler::*;
use viz_runtime::{MAX_POINTS, arrow_revision, time_alignment};

const INDEX_BYTES: u64 = 16 * 1024 * 1024;
const ASSET_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(tag = "format", deny_unknown_fields)]
enum Document {
    #[serde(rename = "viz-lang:gallery@1")]
    Index {
        checker: String,
        examples: Vec<Example>,
    },
    #[serde(rename = "viz-lang:gallery-example@1")]
    Record {
        checker: String,
        example: Box<Example>,
    },
}

#[derive(Deserialize, Serialize)]
struct Example {
    id: String,
    title: String,
    route: String,
    offline: String,
    library: Vec<String>,
    programs: Vec<ProgramRecord>,
    assets: Vec<Asset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    actions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    input: Option<Value>,
    #[serde(flatten)]
    metadata: BTreeMap<String, Value>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ProgramRecord {
    name: String,
    id: String,
    kind: String,
    source: String,
    parameters: Vec<Parameter>,
    fields: Vec<Field>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<Kind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    missing: Option<Missing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    units: Option<[String; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dependencies: Option<BTreeMap<String, Group>>,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Parameter {
    name: String,
    ty: Value,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Field {
    id: String,
    hash: String,
    label: String,
    control: String,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Group {
    key: String,
    definitions: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    label: String,
    href: String,
    bytes: u64,
    sha256: String,
}

#[derive(Default)]
struct Options<'a> {
    id: Option<&'a str>,
    source: Option<&'a str>,
    assets: bool,
    mark: Option<Kind>,
    unit: Option<&'a str>,
    depends: Option<&'a str>,
    module: Option<&'a str>,
    param: Option<Parameter>,
    capability: Option<Capability>,
    action: Option<&'a str>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Capability {
    Source,
    ArrowIpc,
    DenseInput,
    TypedInput,
    ComparisonInput,
    SampledInput,
    VolumeContours,
    VolumeSurface,
    ProjectionDensity,
    HistogramChart,
    DensityLine,
    Kernel,
}

impl Capability {
    fn matches(self, example: &Example) -> bool {
        let input = example.input.as_ref();
        let kind = input.and_then(|i| i.get("kind")).and_then(Value::as_str);
        match self {
            Self::Source => !example.programs.is_empty(),
            Self::ArrowIpc => example
                .assets
                .iter()
                .any(|asset| asset.href.ends_with(".arrows")),
            Self::DenseInput => kind == Some("dense"),
            Self::TypedInput => kind == Some("typed"),
            Self::ComparisonInput => kind == Some("comparison"),
            Self::SampledInput => input
                .and_then(|i| i.get("sampling"))
                .is_some_and(Value::is_object),
            Self::VolumeContours => example.metadata.get("contour").is_some_and(|contour| {
                contour["profile"] == "viz-lang:volume-contours@1"
                    && contour["request"]["expected_grid"].is_string()
                    && contour["request"]["expected_identity"].is_string()
            }),
            Self::VolumeSurface => example.metadata.get("surface").is_some_and(|surface| {
                surface["profile"] == "viz-lang:volume-surface@1"
                    && surface["grid"].is_string()
                    && surface["request"]["style"] == "surface"
                    && surface["request"]["expected_identity"].is_string()
                    && surface["plan"]["surface"]["algorithm"] == "surface_nets"
            }),
            Self::ProjectionDensity => {
                example
                    .metadata
                    .get("projection_density")
                    .is_some_and(|map| {
                        map["abi"] == "viz-lang:linked-density@1"
                            && map["side"] == 32
                            && map["shaderHash"].is_string()
                            && map["bytes"].is_u64()
                            && map["cellInspectionBytes"].is_u64()
                            && map["automaticReadbackBytes"] == 0
                            && map["cell"].as_array().is_some_and(|cell| {
                                cell.len() == 2
                                    && cell.iter().all(|v| v.as_u64().is_some_and(|n| n < 32))
                            })
                    })
            }
            Self::HistogramChart => Companion::Histogram.replay(example).is_some(),
            Self::DensityLine => Companion::DensityLine.replay(example).is_some(),
            Self::Kernel => example
                .programs
                .iter()
                .any(|program| program.kind == "kernel"),
        }
    }
}

fn identifier(value: &str) -> bool {
    let mut bytes = value.bytes();
    bytes
        .next()
        .is_some_and(|b| b == b'_' || b.is_ascii_alphabetic())
        && bytes.all(|b| b == b'_' || b.is_ascii_alphanumeric())
}

fn parameter_filter(value: &str) -> Option<Parameter> {
    let (name, ty) = value.split_once(':')?;
    if !identifier(name) {
        return None;
    }
    let ty = match ty {
        "f64" | "i64" | "bool" => ty,
        "string" => "String",
        _ => return None,
    };
    Some(Parameter {
        name: name.to_owned(),
        ty: json!(ty),
    })
}

impl<'a> Options<'a> {
    fn parse(mut args: &[&'a str]) -> VizResult<Self> {
        let mut options = Self::default();
        while let Some((&arg, rest)) = args.split_first() {
            args = rest;
            match arg {
                "--assets" if !options.assets => options.assets = true,
                "--source" | "--mark" | "--unit" | "--depends" | "--module" | "--param"
                | "--capability" | "--action" => {
                    let Some((&value, rest)) = args.split_first() else {
                        return Err(malformed(format!("{arg} requires a value")));
                    };
                    args = rest;
                    if value.is_empty() || value.starts_with("--") {
                        return Err(malformed(format!("{arg} requires a nonempty value")));
                    }
                    match arg {
                        "--source" if options.source.is_none() => options.source = Some(value),
                        "--unit" if options.unit.is_none() => options.unit = Some(value),
                        "--depends" if options.depends.is_none() => {
                            let key = value
                                .split_once("::")
                                .filter(|(module, name)| identifier(module) && identifier(name));
                            if key.is_none() {
                                return Err(invalid_filter(
                                    "depends",
                                    value,
                                    "expected MODULE::DEFINITION",
                                ));
                            }
                            options.depends = Some(value);
                        }
                        "--module" if options.module.is_none() => {
                            if !identifier(value) {
                                return Err(invalid_filter(
                                    "module",
                                    value,
                                    "expected a library module name",
                                ));
                            }
                            options.module = Some(value);
                        }
                        "--param" if options.param.is_none() => {
                            options.param = Some(parameter_filter(value).ok_or_else(|| {
                                invalid_filter(
                                    "param",
                                    value,
                                    "expected NAME:f64, NAME:i64, NAME:bool, or NAME:string",
                                )
                            })?);
                        }
                        "--action" if options.action.is_none() => {
                            if !matches!(
                                value,
                                "brush"
                                    | "orbit"
                                    | "time"
                                    | "slice"
                                    | "local"
                                    | "trace"
                                    | "surface"
                                    | "density"
                                    | "fraction"
                                    | "density-line"
                                    | "compare-lines"
                                    | "compare-histogram"
                                    | "swap"
                                    | "interval"
                                    | "arrow-review"
                                    | "follow"
                                    | "review"
                                    | "match"
                            ) {
                                return Err(invalid_filter(
                                    "action",
                                    value,
                                    "unknown gallery action",
                                ));
                            }
                            options.action = Some(value);
                        }
                        "--capability" if options.capability.is_none() => {
                            options.capability =
                                Some(serde_json::from_value(json!(value)).map_err(|_| {
                                    invalid_filter(
                                        "capability",
                                        value,
                                        "unknown gallery capability",
                                    )
                                })?);
                        }
                        "--mark" if options.mark.is_none() => {
                            options.mark =
                                Some(serde_json::from_value(json!(value)).map_err(|_| {
                                    malformed("unknown chart mark")
                                        .details(json!({"field":"mark","value":value}))
                                })?);
                        }
                        _ => return Err(malformed(format!("{arg} appears more than once"))),
                    }
                }
                id if options.id.is_none() && !id.starts_with('-') => options.id = Some(id),
                _ => return Err(malformed("unexpected or repeated gallery argument")),
            }
        }
        Ok(options)
    }

    fn program_filters(&self) -> bool {
        self.mark.is_some() || self.unit.is_some() || self.param.is_some()
    }

    fn has_filters(&self) -> bool {
        self.program_filters()
            || self.depends.is_some()
            || self.module.is_some()
            || self.capability.is_some()
            || self.action.is_some()
    }

    fn matches_program(&self, program: &ProgramRecord) -> bool {
        self.mark.is_none_or(|mark| program.mark == Some(mark))
            && self.unit.is_none_or(|unit| {
                program.mark.is_some()
                    && program
                        .units
                        .as_ref()
                        .is_some_and(|units| units.iter().any(|item| item == unit))
            })
            && self
                .param
                .as_ref()
                .is_none_or(|param| program.parameters.contains(param))
    }

    fn brief_match(&self, example: &Example) -> Option<Value> {
        if self
            .capability
            .is_some_and(|capability| !capability.matches(example))
        {
            return None;
        }
        if self
            .action
            .is_some_and(|action| !example.actions.iter().any(|item| item == action))
        {
            return None;
        }
        let mut brief = brief(example);
        if !example.actions.is_empty() {
            brief["actions"] = json!(example.actions);
        }
        if matches!(self.capability, Some(Capability::ProjectionDensity)) {
            let map = &example.metadata["projection_density"];
            brief["projection_density"] = json!({
                "side":map["side"],"cell":map["cell"],"counted":map["counted"],
                "route":map["route"],"offline":map["offline"],"shader_hash":map["shaderHash"],
                "resident_bytes":map["bytes"],"cell_inspection_bytes":map["cellInspectionBytes"],
                "automatic_readback_bytes":map["automaticReadbackBytes"],
                "command":map["command"]
            });
        }
        for (port, requested) in [
            (
                Companion::Histogram,
                matches!(self.action, Some("fraction" | "compare-histogram" | "swap"))
                    || matches!(self.capability, Some(Capability::HistogramChart)),
            ),
            (
                Companion::DensityLine,
                matches!(
                    self.action,
                    Some("density-line" | "compare-lines" | "compare-histogram" | "swap")
                ) || matches!(self.capability, Some(Capability::DensityLine)),
            ),
        ] {
            if !requested {
                continue;
            }
            let key = port.key();
            let replay = port.replay(example)?;
            brief[key] = json!({
                "definition":replay["definition"],"id":replay["id"],
                "producer_chart":replay["producer_chart"],"producer_counted":replay["producerCounted"],
                "producer_rows":replay["producerRows"],"native_recipe_id":replay["native_recipe_id"],
                "bins":replay["bins"],"bin":replay["bin"],"brush":replay["brush"],"slice":replay["slice"],
                "resident_bytes":replay["storageBytes"],"automatic_readback_bytes":replay["automaticReadbackBytes"],
                "route":replay["route"],"offline":replay["offline"],"asset":replay["asset"],
                "command":replay["command"]
            });
            if port == Companion::DensityLine {
                brief[key]["cell"] = replay["cell"].clone();
                brief[key]["direction"] = replay["direction"].clone();
                brief[key]["selector_bytes"] = replay["densityLine"]["selectorBytes"].clone();
                brief[key]["shared_density_bytes"] = replay["densityLine"]["bytes"].clone();
                if self.action == Some("compare-lines") {
                    let comparison = replay.get("comparison")?;
                    brief[key]["comparison"] = comparison.clone();
                } else if matches!(self.action, Some("compare-histogram" | "swap")) {
                    brief[key]["mixed"] = replay.get("mixed")?.clone();
                }
            }
        }
        if is_time_alignment(example) {
            let alignment = gallery_alignment(example);
            if matches!(self.action, Some("interval" | "follow")) && alignment.is_none() {
                return None;
            }
            if let Some(alignment) = alignment {
                brief["time_alignment"] = alignment.brief();
            }
        } else if self.action == Some("interval") {
            brief["tide_interval"] = tide_interval(example)?.clone();
        }
        if self.action == Some("arrow-review") {
            let (review, [before, after]) = arrow_review(example)?;
            brief["arrow_review"] = review.clone();
            brief["arrow_review"]["assets"] = json!({
                "before":example.assets[before], "after":example.assets[after],
            });
        }
        if matches!(self.capability, Some(Capability::VolumeContours)) {
            let contour = &example.metadata["contour"];
            brief["contour"] = json!({
                "request": contour["request"], "value_units": contour["value_units"],
                "coordinate": contour["coordinate"], "spatial_units": contour["spatial_units"],
                "segments": contour["segments"], "plane_identity": contour["plane_identity"]
            });
        }
        if matches!(self.capability, Some(Capability::VolumeSurface)) {
            let surface = &example.metadata["surface"];
            let plan = &surface["plan"];
            brief["surface"] = json!({
                "grid":surface["grid"],"request":surface["request"],"scene":surface["scene"],
                "value_units":surface["value_units"],"spatial_units":surface["spatial_units"],
                "shader_hash":plan["shader_hash"],"precision":plan["precision"],
                "point_bytes":plan["surface"]["point_bytes"],"edge_bytes":plan["surface"]["edge_bytes"],
                "depth_bytes":plan["surface"]["depth_bytes"],"indirect_bytes":plan["surface"]["indirect_bytes"]
            });
        }
        if self.program_filters() {
            let programs = example
                .programs
                .iter()
                .filter(|program| self.matches_program(program))
                .map(|program| &program.name)
                .collect::<Vec<_>>();
            if programs.is_empty() {
                return None;
            }
            brief["matched_programs"] = json!(programs);
        }
        if self.depends.is_some() || self.module.is_some() {
            let dependencies = example
                .library
                .iter()
                .filter(|key| self.depends.is_none_or(|dep| *key == dep))
                .filter(|key| {
                    self.module.is_none_or(|module| {
                        key.split_once("::").is_some_and(|(name, _)| name == module)
                    })
                })
                .collect::<Vec<_>>();
            if dependencies.is_empty() {
                return None;
            }
            brief["matched_dependencies"] = json!(dependencies);
        }
        Some(brief)
    }
}

fn replay_route(route: &str, query: &str) -> String {
    match route.split_once('#') {
        Some((page, chart)) => format!("{page}?{query}#{chart}"),
        None => format!("{route}?{query}"),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Companion {
    Histogram,
    DensityLine,
}

impl Companion {
    fn key(self) -> &'static str {
        match self {
            Self::Histogram => "histogram_chart",
            Self::DensityLine => "density_line",
        }
    }

    /// Derive all executable arguments independently of the supplied command.
    /// The file and route come from the example's existing input contract.
    fn parameters(self, example: &Example, replay: &Value, bin: u64) -> Option<(String, String)> {
        match self {
            Self::Histogram => {
                if replay.get("port").is_some()
                    || replay.get("densityLine").is_some()
                    || replay["brush"] != json!([0, 0, 0.5, 1])
                {
                    return None;
                }
                Some((
                    format!("fraction={bin}"),
                    format!("--brush 0 0 0.5 1 --slice 0 1 --brush-fraction --fraction-bin {bin}"),
                ))
            }
            Self::DensityLine => {
                let map = example.metadata.get("projection_density")?;
                let [column, row]: [u32; 2] =
                    serde_json::from_value(replay["cell"].clone()).ok()?;
                let direction = replay["direction"].as_str()?;
                let (index, slot, brush, edges) = match direction {
                    "row" => (row, column, json!([0, 0, 0.5, 1]), "0 0 0.5 1"),
                    "column" => (column, row, json!([0, 0, 1, 0.5]), "0 0 1 0.5"),
                    _ => return None,
                };
                let port = &replay["densityLine"];
                if !Capability::ProjectionDensity.matches(example)
                    || replay["port"] != "density-line"
                    || port["abi"] != DensityLinePort::ABI
                    || port["selectorBytes"] != DensityLine::SELECTOR_BYTES
                    || port["side"] != DensityLine::SIDE
                    || replay["bins"] != DensityLine::SIDE
                    || replay["producerCounted"] != map["counted"]
                    || replay["cell"] != map["cell"]
                    || port["shaderHash"] != map["shaderHash"]
                    || port["bytes"] != map["bytes"]
                    || slot as u64 != bin
                    || replay["brush"] != brush
                {
                    return None;
                }
                Some((
                    format!("density={column},{row}&line={direction}"),
                    format!(
                        "--brush {edges} --slice 0 1 --density-line {direction} {index} --fraction-bin {bin} --fraction-counts"
                    ),
                ))
            }
        }
    }

    fn replay(self, example: &Example) -> Option<&Value> {
        let replay = example.metadata.get(self.key())?;
        let producer = replay["producer_chart"].as_str()?;
        let rows = replay["producerRows"].as_u64()?;
        let bins = replay["bins"].as_u64()?;
        let bin = replay["bin"].as_u64()?;
        let counted = replay["producerCounted"].as_bool()?;
        let (query, options) = self.parameters(example, replay, bin)?;
        if replay["abi"] != HistogramChart::ABI
            || replay["chart"] != "brush_fraction"
            || !identifier(producer)
            || !example
                .programs
                .iter()
                .any(|program| program.name == producer)
            || !(1..=webgpu::MAX_GPU_PAIRS as u64).contains(&rows)
            || !(4..=128).contains(&bins)
            || bin >= bins
            || replay["slice"] != json!([0, 1])
            || replay["storageBytes"] != 32 * bins + 32
            || replay["automaticReadbackBytes"] != 0
            || replay["route"] != replay_route(&example.route, &query)
            || replay["offline"] != replay_route(&example.offline, &query)
            || ["id", "definition", "producerKernel", "native_recipe_id"]
                .iter()
                .any(|key| !replay[*key].as_str().is_some_and(sha256))
        {
            return None;
        }
        let asset = &replay["asset"];
        let file = if counted {
            let href = asset["href"].as_str()?;
            let bytes_hash = asset["sha256"].as_str()?;
            if asset["kind"] != "arrow-ipc"
                || !sha256(bytes_hash)
                || !example
                    .assets
                    .iter()
                    .any(|a| a.href == href && a.sha256 == bytes_hash)
            {
                return None;
            }
            href.strip_prefix("./gallery-data/")?
                .strip_suffix(".arrows")?
        } else {
            let input = example.input.as_ref()?;
            let file = asset["file"].as_str()?.strip_suffix(".arrows")?;
            if asset["kind"] != "dense"
                || input["kind"] != "dense"
                || asset["generator"] != input["generator"]
                || input["rows"] != rows
                || asset["generator"] != file
            {
                return None;
            }
            file
        };
        let prefix = format!("viz stream-review {producer}.viz {producer} {file}.arrows {rows}");
        let command = format!("{prefix} {options}");
        if self == Self::DensityLine {
            let paired = example.actions.iter().any(|a| a == "compare-lines");
            let column = replay["direction"] == "column";
            let other = if column { "row" } else { "column" };
            if paired || replay.get("comparison").is_some() {
                let params = format!("{query}&compareLine={other},{bin}");
                let expected = json!({"direction":other,"index":bin,
                    "route":replay_route(&example.route, &params),
                    "offline":replay_route(&example.offline, &params),
                    "command":format!("{command} --compare-line {other} {bin}")});
                if !paired || replay["comparison"] != expected {
                    return None;
                }
            }
            let mixed = example
                .actions
                .iter()
                .any(|a| matches!(a.as_str(), "compare-histogram" | "swap"));
            if mixed || replay.get("mixed").is_some() {
                let histogram = Self::Histogram.replay(example)?;
                let [x, y]: [u64; 2] = serde_json::from_value(replay["cell"].clone()).ok()?;
                let focus = if column { x } else { y };
                let params = format!("density={x},{y}&line=histogram&compareLine={other},{bin}");
                let expected = json!({"direction":other,"index":bin,"bin":focus,
                    "brush":histogram["brush"],"slice":histogram["slice"],
                    "route":replay_route(&example.route, &params),
                    "offline":replay_route(&example.offline, &params),
                    "command":format!("{prefix} --brush 0 0 0.5 1 --slice 0 1 --brush-fraction --compare-line {other} {bin} --fraction-bin {focus} --fraction-counts")});
                if !mixed
                    || replay["mixed"] != expected
                    || focus >= histogram["bins"].as_u64()?
                    || [
                        "producer_chart",
                        "producerRows",
                        "producerCounted",
                        "producerKernel",
                        "definition",
                        "consumerKernel",
                        "asset",
                    ]
                    .iter()
                    .any(|&k| histogram[k] != replay[k])
                {
                    return None;
                }
            }
        }
        (slug(file) && replay["command"] == command).then_some(replay)
    }

    fn check(
        self,
        example: &Example,
        record: &ProgramRecord,
        producer: &Program,
        replay: &Value,
    ) -> VizResult<()> {
        let compile_error = |error: Diagnostic| {
            Diagnostic::new("E_GALLERY_PROGRAM", "cannot check gallery histogram chart")
                .at(&record.name)
                .details(json!({"example":example.id,"field":self.key(),"diagnostic":error}))
        };
        let report = verify(producer).map_err(compile_error)?;
        let plan = gpu_kernel(producer, &report.facts, &record.name)
            .and_then(|kernel| {
                kernel.plan_linked_rows(
                    &producer[&record.name],
                    replay["producerRows"]
                        .as_u64()
                        .expect("validated row count") as usize,
                )
            })
            .map_err(compile_error)?;
        let chart = stdlib::linked("charts", "brush_fraction").map_err(compile_error)?;
        let counted = replay["producerCounted"] == true;
        let compile = |counted| {
            match self {
                Self::Histogram => {
                    HistogramChart::compile(&plan, counted, &chart, "brush_fraction")
                }
                Self::DensityLine => {
                    HistogramChart::compile_density_line(&plan, counted, &chart, "brush_fraction")
                }
            }
            .map_err(compile_error)
        };
        let recipe = compile(counted)?.description();
        for (key, value) in recipe.as_object().expect("histogram chart descriptor") {
            if replay[key] != *value {
                return Err(mismatch(example, record, &format!("{}.{key}", self.key())));
            }
        }
        let native_id = if counted {
            recipe["id"].clone()
        } else {
            json!(compile(true)?.id())
        };
        if replay["native_recipe_id"] != native_id {
            return Err(mismatch(
                example,
                record,
                &format!("{}.native_recipe_id", self.key()),
            ));
        }
        Ok(())
    }
}

fn invalid_filter(field: &str, value: &str, message: &str) -> Diagnostic {
    malformed(message).details(json!({"field":field,"value":value}))
}

fn malformed(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_GALLERY_FORMAT", message)
}

fn sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn slug(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

fn read_document(path: &Path) -> VizResult<Document> {
    let io_error = |e: io::Error| Diagnostic::new("E_GALLERY_IO", e.to_string());
    if !fs::metadata(path).map_err(io_error)?.is_file() {
        return Err(Diagnostic::new(
            "E_GALLERY_IO",
            "expected a gallery JSON file",
        ));
    }
    let file = File::open(path).map_err(io_error)?;
    let mut contents = Vec::new();
    file.take(INDEX_BYTES + 1)
        .read_to_end(&mut contents)
        .map_err(io_error)?;
    if contents.len() as u64 > INDEX_BYTES {
        return Err(malformed("gallery JSON exceeds 16 MiB"));
    }
    serde_json::from_slice(&contents).map_err(|e| malformed(e.to_string()))
}

fn check_header(checker: &str, examples: &[Example]) -> VizResult<()> {
    if !sha256(checker) {
        return Err(malformed("invalid compiler identity").details(json!({"field":"checker"})));
    }
    if examples.is_empty() {
        return Err(malformed("gallery has no examples"));
    }
    let mut names = BTreeSet::new();
    for example in examples {
        if !slug(&example.id) || !names.insert(&example.id) {
            return Err(
                malformed("expected unique gallery IDs").details(json!({"field":"examples.id"}))
            );
        }
        if example.title.trim().is_empty()
            || (example.programs.is_empty() && example.assets.is_empty())
        {
            return Err(
                malformed("expected a titled example with a program or asset").at(&example.id),
            );
        }
    }
    Ok(())
}

fn brief(example: &Example) -> Value {
    let marks = example
        .programs
        .iter()
        .filter_map(|program| program.mark.map(Kind::name))
        .collect::<BTreeSet<_>>();
    let input = example
        .input
        .as_ref()
        .and_then(Value::as_object)
        .map(|value| {
            ["kind", "rows", "columns", "precision"]
                .into_iter()
                .filter_map(|key| value.get(key).map(|data| (key, data)))
                .collect::<BTreeMap<_, _>>()
        });
    json!({
        "id":example.id,"title":example.title,"marks":marks,"library":example.library,
        "route":example.route,"offline":example.offline,
        "data":{"input":input,"assets":example.assets.len()},
    })
}

fn type_projection(ty: &Type) -> Value {
    match ty {
        Type::F64 => json!("f64"),
        Type::I64 => json!("i64"),
        Type::Bool => json!("bool"),
        _ => json!(ty),
    }
}

fn mismatch(example: &Example, record: &ProgramRecord, field: &str) -> Diagnostic {
    Diagnostic::new(
        "E_GALLERY_STALE",
        format!("checked program differs from gallery field {field}"),
    )
    .at(&record.name)
    .details(json!({"example":example.id,"field":field}))
}

fn check_program(example: &Example, record: &ProgramRecord) -> VizResult<Program> {
    let compile_error = |error: Diagnostic| {
        Diagnostic::new("E_GALLERY_PROGRAM", "cannot check gallery source")
            .at(&record.name)
            .details(json!({"example":example.id,"field":"source","diagnostic":error}))
    };
    let program = parse(&record.source).map_err(compile_error)?;
    let Some(def) = program.get(&record.name) else {
        return Err(mismatch(example, record, "name"));
    };
    if stdlib::closure(&program, &record.name).map_err(compile_error)? != program {
        return Err(mismatch(example, record, "source.closure"));
    }
    let report = verify(&program).map_err(compile_error)?;
    let expected_id = &report.facts[&record.name].id;
    if expected_id != &record.id {
        return Err(mismatch(example, record, "id").details(
            json!({"example":example.id,"field":"id","checked":expected_id,"claimed":record.id}),
        ));
    }
    if def.kind() != record.kind {
        return Err(mismatch(example, record, "kind"));
    }
    let parameters = def
        .params
        .iter()
        .map(|param| Parameter {
            name: param.name.clone(),
            ty: type_projection(&param.ty),
        })
        .collect::<Vec<_>>();
    if parameters.len() != record.parameters.len() {
        return Err(mismatch(example, record, "parameters.length"));
    }
    for (index, (checked, claimed)) in parameters.iter().zip(&record.parameters).enumerate() {
        for (field, matches) in [
            ("name", checked.name == claimed.name),
            ("ty", checked.ty == claimed.ty),
        ] {
            if !matches {
                return Err(mismatch(
                    example,
                    record,
                    &format!("parameters[{index}].{field}"),
                ));
            }
        }
    }
    let fields = editor::fields(&program, &report.facts, &record.name).map_err(compile_error)?;
    if fields.len() != record.fields.len() {
        return Err(mismatch(example, record, "fields.length"));
    }
    for (index, (checked, claimed)) in fields.iter().zip(&record.fields).enumerate() {
        for (field, matches) in [
            ("id", checked.id == claimed.id),
            ("hash", checked.hash == claimed.hash),
            ("label", checked.label == claimed.label),
            ("control", checked.control == claimed.control),
        ] {
            if !matches {
                return Err(mismatch(
                    example,
                    record,
                    &format!("fields[{index}].{field}"),
                ));
            }
        }
    }
    if let Body::Chart(plot) = &def.body {
        for (field, matches) in [
            ("mark", Some(plot.kind) == record.mark),
            ("missing", Some(plot.missing) == record.missing),
            ("units", plot.units == record.units),
        ] {
            if !matches {
                return Err(mismatch(example, record, field));
            }
        }
        let graph = visual_graph(&program, &report.facts, &record.name).map_err(compile_error)?;
        let groups = graph
            .dependency_groups
            .expect("checked graph includes dependency groups");
        let supplied = record
            .dependencies
            .as_ref()
            .ok_or_else(|| mismatch(example, record, "dependencies"))?;
        let groups = [
            ("data", groups.data),
            ("layout", groups.layout),
            ("eligible_device", groups.eligible_device.dependencies),
            ("presentation", groups.presentation),
        ];
        if supplied.len() != groups.len() {
            return Err(mismatch(example, record, "dependencies.length"));
        }
        for (name, group) in groups {
            let candidate = supplied
                .get(name)
                .ok_or_else(|| mismatch(example, record, &format!("dependencies.{name}")))?;
            if group.key != candidate.key {
                return Err(mismatch(
                    example,
                    record,
                    &format!("dependencies.{name}.key"),
                ));
            }
            if group.definitions != candidate.definitions {
                return Err(mismatch(
                    example,
                    record,
                    &format!("dependencies.{name}.definitions"),
                ));
            }
        }
    } else if record.mark.is_some()
        || record.missing.is_some()
        || record.units.is_some()
        || record.dependencies.is_some()
    {
        return Err(mismatch(example, record, "chart_metadata"));
    }
    Ok(program)
}

fn asset_name(href: &str) -> Option<&str> {
    let file = href.strip_prefix("./gallery-data/")?;
    let (stem, extension) = file.split_once('.')?;
    (slug(stem) && matches!(extension, "json" | "geojson" | "glb" | "arrows" | "viz"))
        .then_some(file)
}

fn tide_interval(example: &Example) -> Option<&Value> {
    let interval = example.metadata.get("tide_interval")?;
    let input = example.input.as_ref()?;
    let rows = input["rows"].as_u64()?;
    if input["kind"] != "typed"
        || interval.as_object()?.len() != 4
        || interval["format"] != "viz-lang:tide-interval@1"
        || !sha256(interval["data"].as_str()?)
    {
        return None;
    }
    let [start, end]: [u64; 2] = serde_json::from_value(interval["interval"].clone()).ok()?;
    let gaps = interval["gaps"].as_array()?;
    if start > end || end >= rows || gaps.len() > 64 {
        return None;
    }
    let mut previous = 0;
    for gap in gaps {
        let [from, to]: [u64; 2] = serde_json::from_value(gap.clone()).ok()?;
        if from < previous || from >= to || to > rows {
            return None;
        }
        previous = to;
    }
    Some(interval)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AlignmentRole {
    chart: String,
    rows: usize,
    clock: String,
    budget: usize,
}

struct GalleryAlignment {
    interval: [f64; 2],
    left: AlignmentRole,
    right: AlignmentRole,
    request_asset: usize,
    source_asset: Option<usize>,
}

impl GalleryAlignment {
    fn brief(&self) -> Value {
        json!({"interval":self.interval,"left":self.left,"right":self.right})
    }

    fn verify_assets(
        &self,
        example: &Example,
        programs: &Program,
        request: &[u8],
        source: Option<&[u8]>,
    ) -> VizResult<()> {
        let error = |description| {
            Diagnostic::new("E_GALLERY_ASSET", description)
                .at(&example.id)
                .details(json!({"field":"time_alignment"}))
        };
        let request: time_alignment::TimeAlignmentRequest = serde_json::from_slice(request)
            .map_err(|_| error("invalid published time alignment request"))?;
        let matches_role = |input: &time_alignment::TimeAlignmentSide, claim: &AlignmentRole| {
            input.chart == claim.chart
                && input.rows.len() == claim.rows
                && input.clock == claim.clock
                && input.budget == claim.budget
        };
        if request.interval.map(|v| v.map(f64::to_bits)) != Some(self.interval.map(f64::to_bits))
            || !matches_role(&request.left, &self.left)
            || !matches_role(&request.right, &self.right)
        {
            return Err(error(
                "time alignment request differs from gallery input metadata",
            ));
        }
        if let Some(source) = source {
            let source = std::str::from_utf8(source)
                .ok()
                .and_then(|source| parse(source).ok())
                .ok_or_else(|| error("invalid published time alignment source"))?;
            for side in [&self.left, &self.right] {
                if stdlib::closure(&source, &side.chart).ok()
                    != stdlib::closure(programs, &side.chart).ok()
                {
                    return Err(error(
                        "published time alignment source differs from checked charts",
                    ));
                }
            }
        }
        // Use the same checked CPU path as align-time. No plot or export is
        // produced, and diagnostics never include the underlying asset rows.
        let checked = time_alignment::align(programs, &request)
            .map_err(|_| error("published request does not align the checked timelines"))?;
        if checked.column != "minute"
            || checked.unit != "min"
            || checked.left.value_unit != "m"
            || checked.right.value_unit != "m"
        {
            return Err(error(
                "checked time alignment columns or units differ from Gauges",
            ));
        }
        Ok(())
    }
}

fn is_time_alignment(example: &Example) -> bool {
    example.id == "gauges"
        || example
            .input
            .as_ref()
            .is_some_and(|input| input["kind"] == "time-alignment")
}

fn gallery_alignment(example: &Example) -> Option<GalleryAlignment> {
    let input = example.input.as_ref()?;
    if example.id != "gauges"
        || example.route != "/gauges"
        || input["kind"] != "time-alignment"
        || example.metadata.contains_key("tide_interval")
        || example.programs.len() != 2
        || !["interval", "follow"]
            .iter()
            .all(|&action| example.actions.iter().any(|item| item == action))
    {
        return None;
    }
    let role = |side: &str, name: &str| {
        let role: AlignmentRole = serde_json::from_value(input[side].clone()).ok()?;
        (role.chart == name
            && example.programs.iter().any(|p| {
                p.name == name
                    && p.kind == "chart"
                    && p.parameters.len() == 2
                    && p.parameters
                        .iter()
                        .zip(["minute", "level"])
                        .all(|(param, expected)| param.name == expected && param.ty == "f64")
            })
            && (1..=MAX_POINTS).contains(&role.rows)
            && (1..=MAX_POINTS).contains(&role.budget)
            && !role.clock.is_empty()
            && role.clock.len() <= 128
            && role.clock.trim() == role.clock
            && !role.clock.chars().any(char::is_control))
        .then_some(role)
    };
    let left = role("left", "jetty")?;
    let right = role("right", "lagoon")?;
    let interval: [f64; 2] = serde_json::from_value(input["interval"].clone()).ok()?;
    if !interval.iter().all(|n| n.is_finite())
        || interval[0] > interval[1]
        || left.clock != right.clock
        || input["rows"] != json!([left.rows, right.rows])
        || input["columns"] != json!(["minute", "level"])
    {
        return None;
    }
    let asset = |href: &str| {
        let mut hits = example
            .assets
            .iter()
            .enumerate()
            .filter(|(_, asset)| asset.href == href);
        let (index, asset) = hits.next()?;
        (hits.next().is_none()
            && asset.bytes > 0
            && asset.bytes <= time_alignment::MAX_REQUEST_BYTES as u64
            && sha256(&asset.sha256))
        .then_some(index)
    };
    let request_asset = asset("./gallery-data/gauges.json")?;
    let source_asset = if example
        .assets
        .iter()
        .any(|a| a.href == "./gallery-data/gauges.viz")
    {
        Some(asset("./gallery-data/gauges.viz")?)
    } else {
        None
    };
    Some(GalleryAlignment {
        interval,
        left,
        right,
        request_asset,
        source_asset,
    })
}

fn positions<T: Ord>(
    value: &Value,
    limit: u64,
    position: impl Fn(&Value) -> Option<T>,
) -> Option<()> {
    let count = value["count"].as_u64()?;
    let sample = value["sample"].as_array()?;
    if value.as_object()?.len() != 2
        || count > limit
        || sample.len() as u64 != count.min(arrow_revision::MAX_POSITIONS as u64)
    {
        return None;
    }
    let mut previous = None;
    for point in sample {
        let point = position(point)?;
        if previous.as_ref().is_some_and(|v| v >= &point) {
            return None;
        }
        previous = Some(point);
    }
    Some(())
}

fn arrow_review(example: &Example) -> Option<(&Value, [usize; 2])> {
    let review = example.metadata.get("arrow_review")?;
    let description = review["description"].as_str()?;
    let columns = review["columns"].as_u64()?;
    let rows = &review["rows"];
    let cells = &review["cells"];
    let before = rows["before"].as_u64()?;
    let after = rows["after"].as_u64()?;
    if review.as_object()?.len() != 4
        || rows.as_object()?.len() != 6
        || cells.as_object()?.len() != 2
        || description.trim().is_empty()
        || description.len() > 1024
        || description.chars().any(char::is_control)
        || !(1..=arrow_revision::MAX_COLUMNS as u64).contains(&columns)
        || before.max(after) > arrow_revision::MAX_ROWS as u64
    {
        return None;
    }
    let shared = before.min(after);
    for kind in ["values", "missingness"] {
        positions(&rows[kind], shared, |value| {
            value.as_u64().filter(|row| *row < shared)
        })?;
        positions(&cells[kind], shared * columns, |value| {
            let [row, column]: [u64; 2] = serde_json::from_value(value.clone()).ok()?;
            (row < shared && column < columns).then_some([row, column])
        })?;
    }
    for (kind, total) in [("removed", before), ("added", after)] {
        positions(&rows[kind], total - shared, |value| {
            value.as_u64().filter(|row| (shared..total).contains(row))
        })?;
        if rows[kind]["count"] != total - shared {
            return None;
        }
    }
    // These exact labels name the two review roles. The envelope chart's own
    // Arrow input is a separate asset and never participates in this review.
    let role = |label: &str| {
        let mut assets = example
            .assets
            .iter()
            .enumerate()
            .filter(|(_, a)| a.label == label);
        let (index, asset) = assets.next()?;
        (assets.next().is_none()
            && asset_name(&asset.href)?.ends_with(".arrows")
            && asset.bytes <= arrow_revision::MAX_IPC_BYTES as u64
            && sha256(&asset.sha256))
        .then_some(index)
    };
    let pair = [role("Buoy review · before")?, role("Buoy review · after")?];
    if example.assets[pair[0]].href == example.assets[pair[1]].href {
        return None;
    }
    Some((review, pair))
}

fn check_asset(
    root: &Path,
    example: &Example,
    asset: &Asset,
    index: usize,
    capture_limit: Option<u64>,
) -> VizResult<Option<Vec<u8>>> {
    let error = |message| {
        Diagnostic::new("E_GALLERY_ASSET", message)
            .at(&example.id)
            .details(json!({"asset":index}))
    };
    let filename = asset_name(&asset.href)
        .ok_or_else(|| error("expected a flat ./gallery-data/ asset path"))?;
    if asset.bytes > ASSET_BYTES
        || capture_limit.is_some_and(|limit| asset.bytes > limit)
        || !sha256(&asset.sha256)
    {
        return Err(error("invalid asset byte count or SHA-256"));
    }
    let root_meta =
        fs::symlink_metadata(root).map_err(|_| error("cannot inspect gallery-data directory"))?;
    if !root_meta.is_dir() || root_meta.file_type().is_symlink() {
        return Err(error("gallery-data must be a real directory"));
    }
    let path = root.join(filename);
    let metadata =
        fs::symlink_metadata(&path).map_err(|_| error("cannot inspect published asset"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(error("published asset must be a regular file"));
    }
    let file = File::open(&path).map_err(|_| error("cannot open published asset"))?;
    if file
        .metadata()
        .map_err(|_| error("cannot inspect open asset"))?
        .len()
        != asset.bytes
    {
        return Err(error("published asset length differs from gallery bytes"));
    }
    let mut hash = Sha256::new();
    let mut reader = file.take(asset.bytes + 1);
    let (read, captured) = if capture_limit.is_some() {
        let mut bytes = Vec::new();
        reader
            .read_to_end(&mut bytes)
            .map_err(|_| error("cannot read published asset"))?;
        hash.update(&bytes);
        (bytes.len() as u64, Some(bytes))
    } else {
        let read =
            io::copy(&mut reader, &mut hash).map_err(|_| error("cannot read published asset"))?;
        (read, None)
    };
    if read != asset.bytes {
        return Err(error("published asset length differs from gallery bytes"));
    }
    if format!("{:x}", hash.finalize()) != asset.sha256 {
        return Err(error("published asset SHA-256 differs from gallery digest"));
    }
    Ok(captured)
}

pub fn query(path: &Path, args: &[&str]) -> VizResult<String> {
    let options = Options::parse(args)?;
    let document = read_document(path)?;
    let (checker, examples, record) = match &document {
        Document::Index { checker, examples } => (checker, examples.as_slice(), false),
        Document::Record { checker, example } => {
            (checker, std::slice::from_ref(example.as_ref()), true)
        }
    };
    check_header(checker, examples)?;
    if !record && options.id.is_none() {
        if options.assets || options.source.is_some() {
            return Err(malformed(
                "--assets and --source require an example ID or an inspector record",
            ));
        }
        let mut result = json!({
            "format":"viz-lang:gallery-list@1","checker":checker,
            "verification":{"scope":"index_only","checker_matches":checker == &*CHECKER},
            "examples":examples.iter().filter_map(|example| options.brief_match(example)).collect::<Vec<_>>(),
        });
        if options.has_filters() {
            let mut filters = json!({"mark":options.mark,"unit":options.unit});
            for (key, value) in [
                ("depends", json!(options.depends)),
                ("module", json!(options.module)),
                ("param", json!(options.param)),
                ("capability", json!(options.capability)),
                ("action", json!(options.action)),
            ] {
                if !value.is_null() {
                    filters[key] = value;
                }
            }
            result["filters"] = filters;
        }
        return Ok(format!("{result}\n"));
    }
    if options.has_filters() {
        return Err(malformed(
            "gallery discovery filters require an index listing",
        ));
    }
    let example = if let Some(id) = options.id {
        examples
            .iter()
            .find(|example| example.id == id)
            .ok_or_else(|| Diagnostic::new("E_GALLERY_UNKNOWN", "no such gallery example").at(id))?
    } else {
        &examples[0]
    };
    if checker != &*CHECKER {
        return Err(Diagnostic::new(
            "E_GALLERY_STALE",
            "gallery was produced by a different compiler",
        )
        .at(&example.id)
        .details(json!({"field":"checker","local":&*CHECKER,"claimed":checker})));
    }
    let has_action = |action| example.actions.iter().any(|item| item == action);
    let alignment = if is_time_alignment(example) {
        Some(
            gallery_alignment(example)
                .ok_or_else(|| malformed("invalid time alignment metadata").at(&example.id))?,
        )
    } else {
        None
    };
    let interval = if alignment.is_none()
        && (has_action("interval") || example.metadata.contains_key("tide_interval"))
    {
        Some(
            tide_interval(example)
                .ok_or_else(|| malformed("invalid tide interval").at(&example.id))?,
        )
    } else {
        None
    };
    let arrow = if has_action("arrow-review") || example.metadata.contains_key("arrow_review") {
        Some(
            arrow_review(example)
                .ok_or_else(|| malformed("invalid Arrow revision review").at(&example.id))?,
        )
    } else {
        None
    };
    if has_action("swap") && !example.metadata.contains_key("density_line") {
        return Err(
            malformed("swap requires a mixed histogram and density replay").at(&example.id),
        );
    }
    let mut companions = Vec::new();
    for port in [Companion::Histogram, Companion::DensityLine] {
        if example.metadata.contains_key(port.key()) {
            let replay = port.replay(example).ok_or_else(|| {
                malformed(format!("invalid {} replay", port.key())).at(&example.id)
            })?;
            companions.push((port, replay));
        }
    }
    let mut programs = BTreeSet::new();
    let mut selected = None;
    let mut alignment_programs = Program::new();
    for program in &example.programs {
        if !programs.insert(&program.name) {
            return Err(malformed("repeated program in gallery example").at(&example.id));
        }
        let checked = check_program(example, program)?;
        for &(port, replay) in &companions {
            if replay["producer_chart"] == program.name {
                port.check(example, program, &checked, replay)?;
            }
        }
        if alignment.is_some() && options.assets {
            for (name, definition) in &checked {
                match alignment_programs.get(name) {
                    Some(previous) if previous != definition => {
                        return Err(malformed("time alignment closures conflict").at(&example.id));
                    }
                    None => {
                        alignment_programs.insert(name.clone(), definition.clone());
                    }
                    _ => {}
                }
            }
        }
        if options.source == Some(program.name.as_str()) {
            selected = Some((program, checked));
        }
    }
    if options.assets {
        let directory = path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("gallery-data");
        let mut pair = [None, None];
        let (mut alignment_request, mut alignment_source) = (None, None);
        for (index, asset) in example.assets.iter().enumerate() {
            let role = arrow.and_then(|(_, indices)| indices.iter().position(|i| *i == index));
            let is_request = alignment.as_ref().is_some_and(|a| index == a.request_asset);
            let is_source = alignment
                .as_ref()
                .is_some_and(|a| Some(index) == a.source_asset);
            let capture_limit = if is_request || is_source {
                Some(time_alignment::MAX_REQUEST_BYTES as u64)
            } else {
                role.map(|_| arrow_revision::MAX_IPC_BYTES as u64)
            };
            let bytes = check_asset(&directory, example, asset, index, capture_limit)?;
            if let Some(role) = role {
                pair[role] = bytes;
            } else if is_request {
                alignment_request = bytes;
            } else if is_source {
                alignment_source = bytes;
            }
        }
        if let Some(alignment) = &alignment {
            let request = alignment_request
                .as_deref()
                .ok_or_else(|| malformed("missing time alignment request asset").at(&example.id))?;
            alignment.verify_assets(
                example,
                &alignment_programs,
                request,
                alignment_source.as_deref(),
            )?;
        }
        if let Some((claimed, [before, after])) = arrow {
            let error = || {
                Diagnostic::new(
                    "E_GALLERY_ASSET",
                    "Arrow revision review differs from the published streams",
                )
                .at(&example.id)
                .details(json!({"field":"arrow_review"}))
            };
            let [Some(left), Some(right)] = pair else {
                return Err(error());
            };
            let checked = json!(
                arrow_revision::review_arrow(
                    &left,
                    &example.assets[before].sha256,
                    &right,
                    &example.assets[after].sha256,
                )
                .map_err(|_| error())?
            );
            if ["columns", "rows", "cells"]
                .iter()
                .any(|field| checked[*field] != claimed[*field])
            {
                return Err(error());
            }
        }
    }
    if let Some(name) = options.source {
        let (record, program) = selected.ok_or_else(|| {
            Diagnostic::new("E_GALLERY_UNKNOWN", "no such embedded gallery definition")
                .at(name)
                .details(json!({"example":example.id,"field":"source"}))
        })?;
        let source = render(&program);
        if parse(&source).ok().as_ref() != Some(&program) {
            return Err(mismatch(example, record, "source.roundtrip"));
        }
        return Ok(format!("{source}\n"));
    }
    let mut result = json!({
        "format":"viz-lang:gallery-query@1","checker":checker,"example":example,
        "verification":{
            "scope":if example.programs.is_empty() {"metadata_only"} else {"checked_source"},
            "programs_checked":example.programs.len(),
            "assets":if options.assets {"length_and_sha256"} else {"unchecked"},
            "assets_checked":if options.assets {example.assets.len()} else {0},
            "execution":"none",
        },
    });
    if interval.is_some() {
        result["verification"]["tide_interval"] = json!("index_only");
    }
    if alignment.is_some() {
        result["verification"]["time_alignment"] = json!(if options.assets {
            "checked_request_and_alignment"
        } else {
            "index_only"
        });
        if options.assets {
            result["verification"]["execution"] = json!("cpu_time_alignment");
        }
    }
    if arrow.is_some() {
        result["verification"]["arrow_review"] = json!(if options.assets {
            "counts_and_ordinals"
        } else {
            "index_only"
        });
    }
    Ok(format!("{result}\n"))
}
