#![forbid(unsafe_code)]
mod capabilities;
mod device;
mod flow;
mod gallery;
mod library_test;
mod native;
mod plot;
mod review;
mod ridge;
mod session;
mod stream_review;
mod targets;
mod volume;
mod volume_column;
mod web;
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Read, Write},
    path::PathBuf,
    process::ExitCode,
};
use viz_lang::{Patch, Snapshot, Store};
use viz_lang_compiler::*;

const HELP: &str = r#"viz — viz-lang compiler and local definition store

Usage: viz [--db PATH] COMMAND [ARGS...]

  bench [FLAGS]          Run compiler, GPU, rendering and memory verification
  capabilities           Describe installed compiler, runtime and session support as JSON
  test --std [--details] Check the installed library, chart graphs and direct compilation
  session [--cache-dir DIR]  Reuse checked programs over JSON lines; optionally cache scalar Wasm
  fields FILE NAME       Describe hash-guarded editing controls
  jit BACKEND FILE NAME JSON   Execute a checked f64 plan with an optional native generator
  object BACKEND FILE NAME TARGET OUT   Emit a relocatable ELF object for Linux
                         BACKEND is cranelift or llvm in builds that include the selected generator
                         llvm loads libLLVM.so.19.1 at its first request in a process
  ir FILE NAME           Inspect a checked scalar instruction sequence
  ir FILE NAME --flow    Emit its data dependencies as a flow_map table
  ir FILE NAME --trace JSON   Report executed values and the first failure
  ir FILE NAME --run JSON   Evaluate a numeric plan on one argument array
  graph FILE NAME        Query named visual nodes, expressions and dependencies
  graph FILE NAME --flow [NODE]   Emit a flow_map edge table, optionally focused on one node
  gallery INDEX [--mark MARK] [--unit UNIT] [--param NAME:TYPE]
      [--depends MODULE::DEFINITION] [--module MODULE] [--capability CAPABILITY] [--action ACTION]
      List local gallery examples. Types: f64, i64, bool, string.
      Capabilities: source, arrow-ipc, dense-input, typed-input, comparison-input, sampled-input, kernel, volume-contours, volume-surface, projection-density, histogram-chart, density-line.
      Actions: brush, orbit, time, slice, local, trace, review, match, surface, density, fraction, density-line, compare-lines, compare-histogram, follow, swap, interval, arrow-review.
  gallery INDEX [ID] [--assets] [--source NAME]  Verify an example or print its checked .viz closure
  plan FILE NAME DATA    Explain workgroups, residency and transfer bytes
  compute FILE NAME DATA Run a checked wgpu kernel and return its results
  render FILE NAME DATA PNG  Render a resident surface to a native PNG
  stream-review FILE CHART DATA ROWS [--box X0 Y0 Z0 X1 Y1 Z1] [--ellipse] [--cumulative] [--equal-tail] [--brush-fraction [--fraction-bin N]] [--inspect] [--png PATH]
      [--source-grid COLUMNS] [--focus-row ORDINAL] [--source-row ORDINAL] [--grid-png PATH]
      [--brush LEFT BOTTOM RIGHT TOP | --brush-cell COLUMN ROW] [--slice LOW HIGH]
      [--density] [--density-cell COLUMN ROW] [--density-line row|column INDEX]
      [--compare-line row|column INDEX] [--move-density-line row|column INDEX]
      [--fraction-counts] [--fraction-png PATH]
                         Measure the Arrow stream, GPU selection and redraws
  histogram-plan FILE PRODUCER ROWS CONSUMER_FILE CHART [--counted] [--density-line]
                         Check a resident histogram or density line consumer without data or a device
  flight-plan DATA SPEC   Inspect a checked telemetry sample and chart table
  flow-profile SPEC       Check the speed of one seed in a public flow field
  flow-plan FILE U V SPEC  Inspect two velocity kernels and retained trajectory storage
  flow FILE U V SPEC PNG  Draw trajectories to a new PNG using native wgpu
  volume-contours DATA SPEC Extract checked isolines on a physical volume slice
  volume-profile DATA SPEC Extract a checked line through a voxel on X, Y or Z
  ridge-profile REQUEST  Extract a checked East or North transect through a source ordinal
  signal-lag DATA REQUEST Compare paired signals at signed sample delays
  align-time FILE REQUEST Compare observed time coverage on a shared clock
  volume-column-plan SCENE REQUEST  Inspect a resident voxel column plan
  volume-column SCENE REQUEST [--inspect [INDEX]] [--png PATH]  Draw a column
  volume-plan DATA SPEC   Inspect a checked volume grid, view and memory plan
  volume DATA SPEC PNG    Render plume or a local volume JSON to a new PNG
  compare-png BASE PNG OPTIONS  Compare two local captures with declared tolerances
  match REQUEST          Match keyed or geographic JSON datasets
  compare FILE SPEC      Coordinate two reference scatters by key and units
  compare-db NAME [REV]  Open a pinned comparison as a local editor packet
  compare-guard NAME PATCH [--allow-peer-rebase]  Guard typed comparison edits
  arrow FILE             Inspect Arrow IPC fields, units and record batches
  check FILE             Check types, effects, finite laws and chart proofs
  run FILE NAME JSON     Interpret a pure function with a JSON array of inputs
  plot FILE NAME DATA    Check chart data and summarize the computed layout
  web FILE CHART DATA OUT  Build one standalone interactive HTML chart
  std                    List checked standard charts, kernels, editor controls and targets
  kernel FILE NAME       Inspect the WebGPU ABI, validated WGSL and proof receipt
  wgsl FILE NAME         Write a validated WebGPU compute shader to stdout
  wasm FILE NAME OUT     Emit a scalar Wasm module (or a GPU module for a chart)
  gpu FILE NAME OUT      Emit a WebGPU-backed Wasm module for a kernel or chart
  prove FILE NAME        Check a scalar contract with Z3
  smt FILE NAME          Write the corresponding SMT-LIB queries
  emit FILE              Write Rust source to stdout
  fmt FILE               Write canonical viz-lang to stdout (discards comments)

  init FILE              Create the first checked snapshot
  init --std             Check the visualization library into a new store
  rules [REV]            Inspect chart requirements at a checked revision
  requirement-fields CHART FIXTURE  Describe guarded numeric requirement edits
  audit POLICY [REV]     Check a revision against architecture rules
  evidence [REV]         Rebuild an evidence manifest without publishing
  replay MANIFEST [REV]  Recompute portable claims and compare native fingerprints
  plan-db NAME DATA      Compute a plan directly from a checked snapshot
  kernel-db NAME         Read a cached WGSL and Wasm descriptor
  compute-db NAME DATA   Execute a checked snapshot on native wgpu
  render-db NAME DATA PNG  Render from a checked snapshot
  studio-db NAME DATA    Export a checked Studio snapshot as JSON
  web-db NAME DATA HTML  Export a checked snapshot as a standalone chart
  list [SIGNATURE]       List definitions, optionally by exact signature
  show NAME [REV]        Source, id, effects, callers and affected laws
  callers NAME           Direct and transitive callers
  eval NAME JSON         Interpret a pure function from the latest snapshot
  plot-db NAME DATA      Inspect a chart from the latest snapshot
  preview PATCH          Validate a JSON proposal without publishing
  apply PATCH            Revalidate and publish a JSON proposal atomically
  review PATCH CHART DATA [--cold-artifacts] Compare a proposal on native compilation and drawing
  review-fixtures PATCH CHART  Compare stored visual fixtures on a private candidate
  transfer-requirements PATCH CHART  Review a disjoint assertion draft on a newer revision
  review-requirements PATCH CHART  Review visual fixture changes on the checked chart
  import BASE FILE       Replace a complete projection under implementation rules
  export [REV]           Write canonical viz-lang to stdout
  diff FROM [TO]         List edits and changed semantic identities
  history                Revisions, reasons and checker fingerprints
  verify                 Recheck head independently of stored evidence

Charts with eligible integer transforms require Z3 on PATH or VIZ_Z3.
Plot DATA is Arrow IPC (.arrow, .arrows) or JSON with an array of rows or {"rows":[...],"categories":[...]}.
Rows may be arrays or named objects. Omitted counts include nulls and filtered rows.
Append --json-chart to plot or plot-db for the complete bound chart.
Plot and plot-db report data_hash for DATA as given, before grouping or dropped rows; studio-db reports it as data_id.
Use .viz for source files. FILE, DATA and PATCH accept - for stdin. Default store: .viz-lang/store.sqlite
Example patch: {"base":1,"put":"fn rate() -> i64 { 8 }"}
Success is JSON except help, version, fmt, emit, wgsl, smt and export. Errors are JSON on stderr.
"#;

fn usage() -> Diagnostic {
    Diagnostic::new("E_USAGE", "unexpected command or arguments").hint("Run viz --help")
}
fn io_error(e: io::Error) -> Diagnostic {
    Diagnostic::new("E_IO", e.to_string())
}
fn read(path: &str) -> VizResult<String> {
    if path == "-" {
        let mut buf = String::new();
        io::stdin().read_to_string(&mut buf).map_err(io_error)?;
        Ok(buf)
    } else {
        fs::read_to_string(path).map_err(|e| Diagnostic::new("E_IO", format!("{path}: {e}")))
    }
}
fn source(path: &str) -> VizResult<String> {
    if path == "-" {
        read(path)
    } else {
        source_file(path)
    }
}
fn bounded_text(path: &str, limit: usize, code: &str) -> VizResult<String> {
    let input: Box<dyn Read> = if path == "-" {
        Box::new(io::stdin())
    } else {
        Box::new(fs::File::open(path).map_err(io_error)?)
    };
    let mut text = String::new();
    input
        .take(limit as u64 + 1)
        .read_to_string(&mut text)
        .map_err(io_error)?;
    if text.len() > limit {
        return Err(
            Diagnostic::new(code, "input exceeds the byte budget").details(json!({"limit":limit}))
        );
    }
    Ok(text)
}
fn read_png(path: &str) -> VizResult<Vec<u8>> {
    let file = fs::File::open(path).map_err(io_error)?;
    let mut bytes = Vec::new();
    file.take(viz_lang::MAX_PNG_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() > viz_lang::MAX_PNG_BYTES {
        return Err(Diagnostic::new(
            "E_IMAGE",
            "PNG exceeds the 20 MiB input limit",
        ));
    }
    Ok(bytes)
}
fn rev(s: &str) -> VizResult<i64> {
    s.parse()
        .map_err(|_| Diagnostic::new("E_REVISION", "expected a revision number"))
}
fn json_error(e: serde_json::Error) -> Diagnostic {
    Diagnostic::new("E_JSON", e.to_string())
}
fn result(v: Value) -> String {
    format!("{v}\n")
}
fn native_program(file: &str) -> VizResult<std::rc::Rc<viz_runtime::session::ProgramEntry>> {
    checked_native_source(&source(file)?)
}

fn checked_native_source(text: &str) -> VizResult<std::rc::Rc<viz_runtime::session::ProgramEntry>> {
    let (entry, _) = viz_runtime::session::check_against(text, &Default::default())?;
    if entry.program.is_empty() {
        return Err(Diagnostic::new("E_EMPTY", "no definitions"));
    }
    prove::chart_gate(&entry.program, &entry.report.facts, &())?;
    Ok(entry)
}

fn checked(p: &Program) -> VizResult<Value> {
    if p.is_empty() {
        return Err(Diagnostic::new("E_EMPTY", "no definitions"));
    }
    let report = verify(p)?;
    let proofs = prove::chart_gate(p, &report.facts, &())?;
    let imports: Vec<_> = p
        .values()
        .filter(|d| matches!(d.body, Body::Rust(_)))
        .map(|d| &d.name)
        .collect();
    Ok(json!({"checked":report.checked,"laws":report.laws,"proofs":proofs,"rust_imports":imports}))
}
fn recheck(s: &Snapshot) -> VizResult<Report> {
    if s.checker != *CHECKER && parse(&render(&s.program))? != s.program {
        return Err(Diagnostic::new(
            "E_STORE",
            "stored program no longer round-trips under this checker",
        ));
    }
    let report = verify(&s.program)?;
    for (n, f) in &report.facts {
        if f.id != s.facts[n].id {
            return Err(Diagnostic::new("E_STORE", "inconsistent resolved identity").at(n));
        }
    }
    Ok(report)
}

// Never execute evidence from another compiler without first rechecking the
// snapshot. A read must not silently publish a new revision.
fn executable(store: &Store) -> VizResult<(Snapshot, prove::ProofReport)> {
    let mut s = store.snapshot(None)?;
    if s.checker != *CHECKER {
        s.facts = recheck(&s)?.facts;
        viz_lang::check_rules(&s.program, &s.facts, &s.rules, &())?;
        s.checker = CHECKER.clone();
    }
    viz_lang::architecture::enforce(s.revision, &s.program, &s.facts, s.architecture.as_ref())?;
    let proofs = store.proofs(&s)?;
    Ok((s, proofs))
}

fn cli() -> VizResult<String> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let a: Vec<_> = args.iter().map(String::as_str).collect();
    let (db, args) = match a.as_slice() {
        ["--db", path, rest @ ..] => (PathBuf::from(path), rest),
        _ => (PathBuf::from(".viz-lang/store.sqlite"), a.as_slice()),
    };
    match args {
        [] | ["help"] | ["--help"] | ["-h"] => return Ok(HELP.to_owned()),
        ["--version"] | ["-V"] => return Ok(format!("viz {}\n", env!("CARGO_PKG_VERSION"))),
        ["capabilities"] => return Ok(result(capabilities::report()?)),
        ["test", "--std"] => return Ok(result(library_test::test(false)?)),
        ["test", "--std", "--details"] => return Ok(result(library_test::test(true)?)),
        ["test" | "capabilities", ..] => return Err(usage()),
        ["session"] => return session::serve(None),
        ["session", "--cache-dir", directory] if !directory.is_empty() => {
            return session::serve(Some(std::path::Path::new(directory)));
        }
        ["session", ..] => {
            return Err(Diagnostic::new(
                "E_REQUEST",
                "Expected session [--cache-dir DIR]",
            ));
        }
        ["bench", flags @ ..] => {
            let runner = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/verify.py");
            let status = std::process::Command::new("python3")
                .arg(runner)
                .args(flags)
                .status()
                .map_err(io_error)?;
            if !status.success() {
                return Err(Diagnostic::new("E_BENCH", "verification suite failed"));
            }
            return Ok(String::new());
        }
        ["fields", file, name] => {
            let unit = targets::Unit::load(file)?;
            return Ok(result(json!(editor::fields(
                &unit.program,
                &unit.report.facts,
                name
            )?)));
        }
        ["jit", backend, file, name, args] => {
            let backend = native::Backend::parse(backend)?;
            let entry = native_program(file)?;
            let args: Vec<f64> = serde_json::from_str(args).map_err(json_error)?;
            let mut cache = native::Cache::default();
            return Ok(result(cache.run(&entry, name, backend, &args)?));
        }
        ["object", backend, file, name, target, output] => {
            let backend = native::Backend::parse(backend)?;
            let entry = native_program(file)?;
            let (bytes, mut report) =
                native::Cache::default().object(&entry, name, backend, target)?;
            // Emit to a new path. In particular, an object must never
            // overwrite the .viz input through an alias or a symlink.
            let mut writer = fs::File::create_new(output).map_err(io_error)?;
            writer.write_all(&bytes).map_err(io_error)?;
            report["output"] = json!(output);
            return Ok(result(report));
        }
        ["ir", file, name, flags @ ..] => {
            let cp = Checkpoint::check(parse(&source(file)?)?, &(), None)?;
            let unit = cp.resolution();
            prove::chart_gate(&unit.program, &unit.report.facts, &())?;
            let plan = cp.numeric_plan(name)?;
            let value = match flags {
                [] => json!(plan),
                ["--flow"] => json!(viz_runtime::numeric_flow(&plan)?),
                ["--trace", raw] => {
                    let args: Vec<f64> = serde_json::from_str(raw).map_err(json_error)?;
                    json!(plan.trace(&args)?)
                }
                ["--run", raw] => {
                    let args: Vec<f64> = serde_json::from_str(raw).map_err(json_error)?;
                    json!(plan.evaluate(&args)?)
                }
                _ => return Err(usage()),
            };
            return Ok(result(value));
        }
        ["graph", file, name, flags @ ..] if matches!(flags, [] | ["--flow"] | ["--flow", _]) => {
            let unit = targets::Unit::load(file)?;
            let graph = visual_graph(&unit.program, &unit.report.facts, name)?;
            if !flags.is_empty() {
                return Ok(result(json!(viz_runtime::graph_flow(
                    &graph,
                    flags.get(1).copied()
                )?)));
            }
            return Ok(result(json!(graph)));
        }
        ["gallery", file, rest @ ..] => {
            return gallery::query(std::path::Path::new(file), rest);
        }
        ["stream-review", file, name, data, rows, opts @ ..] => {
            if *file == "-" && *data == "-" {
                return Err(usage());
            }
            return stream_review::run(&targets::Unit::load(file)?, name, data, rows, opts);
        }
        [
            "histogram-plan",
            file,
            producer,
            rows,
            consumer_file,
            chart,
            flags @ ..,
        ] => {
            if (*file == "-" && *consumer_file == "-")
                || !matches!(
                    flags,
                    [] | ["--counted"]
                        | ["--density-line"]
                        | ["--counted", "--density-line"]
                        | ["--density-line", "--counted"]
                )
            {
                return Err(usage());
            }
            return Ok(result(device::histogram_plan(
                &targets::Unit::load(file)?,
                producer,
                rows,
                &targets::Unit::load(consumer_file)?,
                chart,
                flags.contains(&"--counted"),
                flags.contains(&"--density-line"),
            )?));
        }
        ["flight-plan", data, spec] => {
            if *data == "-" && *spec == "-" {
                return Err(usage());
            }
            let data = bounded_text(data, viz_runtime::flight::MAX_FLIGHT_BYTES, "E_FLIGHT")?;
            let spec = bounded_text(spec, viz_runtime::flight_plan::MAX_SPEC_BYTES, "E_FLIGHT")?;
            return Ok(result(viz_runtime::flight_plan::flight_plan(&data, &spec)?));
        }
        ["volume-contours", data, spec] => {
            if *data == "-" && *spec == "-" {
                return Err(usage());
            }
            return Ok(result(volume::contours(data, spec)?));
        }
        ["volume-column-plan", rest @ ..] => return volume_column::run(rest, false),
        ["volume-column", rest @ ..] => return volume_column::run(rest, true),
        ["volume-profile", data, spec] => {
            if *data == "-" && *spec == "-" {
                return Err(usage());
            }
            return Ok(result(volume::profile(data, spec)?));
        }
        ["ridge-profile", request] => return Ok(result(ridge::run(request)?)),
        ["align-time", file, request] => {
            if *file == "-" && *request == "-" {
                return Err(usage());
            }
            if *file != "-"
                && std::path::Path::new(file)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    != Some("viz")
            {
                return Err(Diagnostic::new(
                    "E_SOURCE_EXTENSION",
                    "expected a .viz source file",
                ));
            }
            let source = bounded_text(file, 2 * 1024 * 1024, "E_LIMIT")?;
            let input = bounded_text(
                request,
                viz_runtime::time_alignment::MAX_REQUEST_BYTES,
                "E_TIME_ALIGNMENT",
            )?;
            let request = serde_json::from_str(&input).map_err(json_error)?;
            let program = checked_native_source(&source)?;
            let alignment = viz_runtime::time_alignment::align_checked(&program, &request)?;
            return Ok(result(json!(alignment)));
        }
        ["signal-lag", data, spec] => {
            if *data == "-" && *spec == "-" {
                return Err(usage());
            }
            let data = bounded_text(data, 1 << 20, "E_SIGNAL")?;
            let spec = bounded_text(spec, 16_384, "E_SIGNAL")?;
            let input = serde_json::from_str(&data).map_err(json_error)?;
            let request = serde_json::from_str(&spec).map_err(json_error)?;
            return Ok(result(viz_runtime::signal::signal_lag(input, request)?));
        }
        ["volume-plan", data, spec] | ["volume", data, spec, _] => {
            if *data == "-" && *spec == "-" {
                return Err(usage());
            }
            return Ok(result(volume::run(data, spec, args.get(3).copied())?));
        }
        ["compare-png", baseline, candidate, options] => {
            let options = serde_json::from_str(&read(options)?).map_err(json_error)?;
            let report =
                viz_lang::compare_pngs(&read_png(baseline)?, &read_png(candidate)?, &options)?;
            return Ok(result(json!(report)));
        }
        ["flow-profile", spec] => {
            let raw = bounded_text(spec, 16_384, "E_FLOW_PROFILE")?;
            let request = serde_json::from_str(&raw).map_err(json_error)?;
            return Ok(result(viz_runtime::flow_profile::public_profile(request)?));
        }
        ["flow-plan", file, u, v, spec] | ["flow", file, u, v, spec, _] => {
            if *file == "-" && *spec == "-" {
                return Err(usage());
            }
            let unit = targets::Unit::load(file)?;
            return Ok(result(flow::run(
                &unit.program,
                [u, v],
                spec,
                args.get(5).copied(),
            )?));
        }
        ["compare", file, spec] => {
            if *file == "-" && *spec == "-" {
                return Err(usage());
            }
            let unit = targets::Unit::load(file)?;
            let spec = serde_json::from_str(&read(spec)?).map_err(json_error)?;
            return Ok(result(json!(viz_runtime::compare::compare(
                &unit.program,
                &unit.report,
                &spec
            )?)));
        }
        ["match", request] => {
            return Ok(result(viz_runtime::matching::match_data(
                &serde_json::from_str(&read(request)?).map_err(json_error)?,
            )?));
        }
        ["arrow", path] => {
            let plot::Input::Arrow(bytes) = plot::Input::load(path)? else {
                return Err(Diagnostic::new("E_ARROW", "expected an IPC file or stream"));
            };
            return Ok(result(viz_runtime::input::inspect_arrow(&bytes)?));
        }
        ["plan" | "compute", file, name, data] | ["render", file, name, data, _] => {
            if file == data && *file == "-" {
                return Err(usage());
            }
            let action = match args[0] {
                "plan" => device::Action::Plan,
                "compute" => device::Action::Compute,
                _ if *file != args[4] => device::Action::Render(args[4]),
                _ => return Err(usage()),
            };
            return Ok(result(device::run(
                &targets::Unit::load(file)?,
                name,
                data,
                action,
            )?));
        }
        ["check", file] => return Ok(result(checked(&parse(&source(file)?)?)?)),
        ["run", file, n, raw] => {
            let p = parse(&source(file)?)?;
            verify(&p)?;
            return Ok(result(run(
                &p,
                n,
                serde_json::from_str(raw).map_err(json_error)?,
            )?));
        }
        ["plot", file, name, data] | ["plot", file, name, data, "--json-chart"] => {
            return Ok(result(plot::file(file, name, data, args.len() == 5)?));
        }
        ["web", file, name, data, dest] => return Ok(result(web::export(file, name, data, dest)?)),
        ["std"] => return Ok(result(stdlib::catalog()?)),
        ["kernel", file, name] => return Ok(result(targets::Unit::load(file)?.describe(name)?)),
        ["wgsl", file, name] => {
            let (k, _) = targets::Unit::load(file)?.kernel(name)?;
            webgpu::validate_wgsl(&k)?;
            return Ok(k.wgsl);
        }
        ["wasm" | "gpu", file, name, dest] => {
            return targets::emit(file, name, dest, args[0] == "gpu");
        }
        ["prove", file, name] => {
            return Ok(result(viz_lang::prove::prove(
                &parse(&source(file)?)?,
                name,
            )?));
        }
        ["smt", file, name] => return viz_lang::prove::smt(&parse(&source(file)?)?, name),
        ["emit", file] => return compile(&source(file)?),
        ["fmt", file] => return Ok(render(&parse(&source(file)?)?)),
        ["init", _] => {
            if let Some(parent) = db.parent() {
                fs::create_dir_all(parent).map_err(io_error)?;
            }
        }
        ["plan-db" | "compute-db" | "studio-db", _, _]
        | ["render-db" | "web-db", _, _, _]
        | ["kernel-db", _]
        | ["compare-db", _]
        | ["compare-db", _, _]
        | ["compare-guard", _, _]
        | ["compare-guard", _, _, "--allow-peer-rebase"]
        | ["audit", _]
        | ["audit", _, _]
        | ["evidence"]
        | ["evidence", _]
        | ["replay", _]
        | ["replay", _, _]
        | ["rules"]
        | ["rules", _]
        | ["requirement-fields", _, _]
        | ["plot-db", _, _]
        | ["plot-db", _, _, "--json-chart"]
        | ["list", ..]
        | ["show", ..]
        | ["callers", ..]
        | ["eval", ..]
        | ["preview", ..]
        | ["apply", ..]
        | [
            "review" | "review-fixtures" | "review-requirements" | "transfer-requirements",
            ..,
        ]
        | ["import", ..]
        | ["export", ..]
        | ["diff", ..]
        | ["history"]
        | ["verify"] => {
            if !db.is_file() {
                return Err(
                    Diagnostic::new("E_STORE", format!("no store at {}", db.display()))
                        .hint("Run viz init FILE first"),
                );
            }
        }
        _ => return Err(usage()),
    }
    let mut store = match args {
        [
            "review"
            | "review-fixtures"
            | "review-requirements"
            | "transfer-requirements"
            | "requirement-fields",
            ..,
        ] => Store::open_read_only(db)?,
        _ => Store::open(db)?,
    };
    let value = match args {
        ["plan-db" | "compute-db", name, data] | ["render-db", name, data, _] => {
            let action = match args[0] {
                "plan-db" => device::Action::Plan,
                "compute-db" => device::Action::Compute,
                _ => device::Action::Render(args[3]),
            };
            device::run(&targets::Unit::stored(&store, name)?, name, data, action)?
        }
        ["studio-db", name, data] => {
            let (snapshot, _) = executable(&store)?;
            web::studio(&snapshot, name, data)?
        }
        ["web-db", name, data, dest] => {
            web::export_unit(targets::Unit::stored(&store, name)?, name, data, dest)?
        }
        ["kernel-db", name] => targets::Unit::stored(&store, name)?.describe(name)?,
        ["audit", path] | ["audit", path, _] => {
            let policy = serde_json::from_str(&read(path)?)
                .map_err(|e| Diagnostic::new("E_ARCH_POLICY", e.to_string()))?;
            let selected = store.snapshot(args.get(2).map(|r| rev(r)).transpose()?)?;
            json!(viz_lang::architecture::audit(&selected, &policy)?)
        }
        ["evidence"] | ["evidence", _] => {
            let selected = store.snapshot(args.get(1).map(|r| rev(r)).transpose()?)?;
            json!(viz_lang::replay::manifest(&selected)?)
        }
        ["replay", path] | ["replay", path, _] => {
            let claimed = serde_json::from_str(&read(path)?).map_err(json_error)?;
            let selected = store.snapshot(args.get(2).map(|r| rev(r)).transpose()?)?;
            json!(viz_lang::replay::replay(&selected, &claimed)?)
        }
        ["compare-db", name] | ["compare-db", name, _] => {
            let selected = store.snapshot(args.get(2).map(|r| rev(r)).transpose()?)?;
            json!(viz_lang::multiview::packet(&selected, name)?)
        }
        ["compare-guard", name, path] | ["compare-guard", name, path, "--allow-peer-rebase"] => {
            let patch: Patch = serde_json::from_str(&read(path)?).map_err(json_error)?;
            json!(store.guard_comparison(name, &patch, args.len() == 4)?)
        }
        ["requirement-fields", chart, fixture] => store.requirement_fields(chart, fixture)?,
        ["rules"] | ["rules", _] => {
            let s = store.snapshot(args.get(1).map(|r| rev(r)).transpose()?)?;
            let mut output =
                json!({"revision":s.revision,"rules":s.rules,"architecture":s.architecture});
            if !s.comparison_fixtures.is_empty() {
                output["comparison_fixtures"] = json!(s.comparison_fixtures);
            }
            output
        }
        ["init", "--std"] => json!(store.init(&render(&stdlib::program()?))?),
        ["init", file] => json!(store.init(&source(file)?)?),
        ["history"] => json!(store.history()?),
        ["preview" | "apply", path] => {
            let patch: Patch = serde_json::from_str(&read(path)?).map_err(json_error)?;
            json!(if args[0] == "apply" {
                store.apply(&patch)?
            } else {
                store.preview(&patch)?
            })
        }
        ["review", patch_path, chart, data]
        | ["review", patch_path, chart, data, "--cold-artifacts"] => {
            let patch: Patch = serde_json::from_str(&read(patch_path)?).map_err(json_error)?;
            review::compare(&store, &patch, chart, data, args.len() == 5)?
        }
        ["review-fixtures", patch_path, chart] => {
            let patch: Patch = serde_json::from_str(&read(patch_path)?).map_err(json_error)?;
            store.review_fixtures(&patch, chart)?
        }
        ["transfer-requirements", patch_path, chart] => {
            let patch: Patch = serde_json::from_str(&read(patch_path)?).map_err(json_error)?;
            store.transfer_requirements(&patch, chart)?
        }
        ["review-requirements", patch_path, chart] => {
            let patch: Patch = serde_json::from_str(&read(patch_path)?).map_err(json_error)?;
            store.review_requirements(&patch, chart)?
        }
        ["import", base, file] => json!(store.import(rev(base)?, &source(file)?)?),
        ["export"] | ["export", _] => {
            return Ok(render(
                &store
                    .snapshot(args.get(1).map(|s| rev(s)).transpose()?)?
                    .program,
            ));
        }
        ["verify"] => {
            let s = store.snapshot(None)?;
            let report = recheck(&s)?;
            let proofs = prove::chart_gate(&s.program, &report.facts, &())?;
            let evidence = viz_lang::check_rules(&s.program, &report.facts, &s.rules, &())?;
            let architecture = viz_lang::architecture::enforce(
                s.revision,
                &s.program,
                &report.facts,
                s.architecture.as_ref(),
            )?;
            let comparisons = viz_lang::multiview::verified(&s, &report)?;
            let mut targets = Vec::new();
            for (name, d) in &s.program {
                if matches!(d.body, Body::Chart(_) | Body::Kernel(_)) {
                    let built = viz_lang::Artifact::build(&s.program, &report.facts, name)?;
                    if s.checker == *CHECKER {
                        let stored = store.target(&s, name)?;
                        if stored.wasm != built.wasm || stored.kernel != built.kernel {
                            return Err(
                                Diagnostic::new("E_ARTIFACT", "independent build differs").at(name)
                            );
                        }
                    }
                    targets.push(name)
                }
            }
            let mut output = json!({"revision":s.revision,"checked":report.checked,"laws":report.laws,"proofs":proofs,"visual_evidence":evidence,"architecture":architecture,"targets":targets});
            if !comparisons.is_empty() {
                output["comparison_evidence"] = json!(comparisons);
            }
            output
        }
        ["list"] | ["list", _] => {
            let s = store.snapshot(None)?;
            let entries:Vec<_>=s.facts.iter()
                .filter(|(_,f)|args.get(1).is_none_or(|q|f.signature==*q))
                .map(|(n,f)|json!({"name":n,"kind":s.program[n].kind(),"public":s.program[n].public,"signature":f.signature,"id":f.id}))
                .collect();
            json!({"revision":s.revision,"definitions":entries})
        }
        ["show", n] | ["show", n, _] | ["callers", n] => {
            let s = store.snapshot(args.get(2).map(|s| rev(s)).transpose()?)?;
            let d = s
                .program
                .get(*n)
                .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "unknown definition").at(n))?;
            let all = s.callers(n, true);
            let laws: Vec<_> = all
                .iter()
                .filter(|k| matches!(s.program[*k].body, Body::Law(_)))
                .collect();
            let mut v = json!({"revision":s.revision,"name":n,"callers":s.callers(n,false),"dependents":all,"laws":laws});
            if args[0] == "show" {
                v["source"] = json!(render_def(d));
                v["fact"] = json!(s.facts[*n]);
                v["kind"] = json!(d.kind());
                v["needs"] = json!(d.needs);
                if matches!(d.body, Body::Chart(_) | Body::Fn(_) | Body::Kernel(_)) {
                    v["fields"] = json!(editor::fields(&s.program, &s.facts, n)?);
                    if let Body::Chart(plot) = &d.body {
                        v["performance"] = json!(plot.performance);
                    }
                    v["linked_source"] = json!(render(&stdlib::closure(&s.program, n)?));
                }
                if matches!(d.body, Body::Chart(_) | Body::Kernel(_) | Body::Fn(_)) {
                    v["graph"] = json!(visual_graph(&s.program, &s.facts, n)?);
                    v["visual_rules"] = json!(
                        s.rules
                            .iter()
                            .filter(|(_, r)| r.chart == *n)
                            .map(|(key, _)| key)
                            .collect::<Vec<_>>()
                    );
                }
            }
            v
        }
        ["diff", from] | ["diff", from, _] => {
            let a = store.snapshot(Some(rev(from)?))?;
            let b = store.snapshot(args.get(2).map(|s| rev(s)).transpose()?)?;
            let (edited, affected) = a.changes(&b.program, &b.facts);
            let rules = a
                .rules
                .keys()
                .chain(b.rules.keys())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .filter(|k| {
                    a.rules.get(*k).map(viz_lang::VisualRule::identity)
                        != b.rules.get(*k).map(viz_lang::VisualRule::identity)
                })
                .collect::<Vec<_>>();
            let mut visual = a.visual_changes(&b.program, &b.facts, &affected);
            for nodes in visual.nodes.values_mut() {
                nodes.retain(|node| node.change != ChangeKind::Unchanged);
            }
            let fixture_keys = store.visual_fixture_key_changes(a.revision, b.revision)?;
            json!({"from":a.revision,"to":b.revision,"edited":edited,"affected":affected,
                "visual_rules":rules,"visual_changes":visual.nodes,"dependency_group_changes":visual.groups,
                "visual_graph_diagnostics":visual.diagnostics,"visual_fixture_key_changes":fixture_keys,
                "architecture_changed":a.architecture!=b.architecture})
        }
        ["plot-db", name, data] | ["plot-db", name, data, "--json-chart"] => {
            let (s, proofs) = executable(&store)?;
            plot::stored(&s, proofs, name, data, args.len() == 4)?
        }
        ["eval", n, raw] => {
            let (s, _) = executable(&store)?;
            run(
                &s.program,
                n,
                serde_json::from_str(raw).map_err(json_error)?,
            )?
        }
        _ => return Err(usage()),
    };
    Ok(result(value))
}
fn main() -> ExitCode {
    match cli() {
        Ok(s) => match io::stdout().lock().write_all(s.as_bytes()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{}", json!(io_error(e)));
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("{}", json!(e));
            ExitCode::FAILURE
        }
    }
}
