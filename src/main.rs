#![forbid(unsafe_code)]
mod device;
mod plot;
mod review;
mod targets;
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
  fields FILE NAME       Describe hash-guarded chart editing controls
  graph FILE NAME        Query named visual nodes, expressions and dependencies
  plan FILE NAME DATA    Explain workgroups, residency and transfer bytes
  compute FILE NAME DATA Run a checked wgpu kernel and return its results
  render FILE NAME DATA PNG  Render a resident surface to a native PNG
  match REQUEST          Match keyed or geographic JSON datasets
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
  plan-db NAME DATA      Compute a plan directly from a checked snapshot
  kernel-db NAME         Read a cached WGSL and Wasm descriptor
  compute-db NAME DATA   Execute a checked snapshot on native wgpu
  render-db NAME DATA PNG  Render from a checked snapshot
  web-db NAME DATA HTML  Export a checked snapshot as a standalone chart
  list [SIGNATURE]       List definitions, optionally by exact signature
  show NAME [REV]        Source, id, effects, callers and affected laws
  callers NAME           Direct and transitive callers
  eval NAME JSON         Interpret a pure function from the latest snapshot
  plot-db NAME DATA      Inspect a chart from the latest snapshot
  preview PATCH          Validate a JSON proposal without publishing
  apply PATCH            Revalidate and publish a JSON proposal atomically
  review PATCH CHART DATA Compare a proposal on native compilation and drawing
  import BASE FILE       Replace a complete projection under implementation rules
  export [REV]           Write canonical viz-lang to stdout
  diff FROM [TO]         List edits and changed semantic identities
  history                Revisions, reasons and checker fingerprints
  verify                 Recheck head independently of stored evidence

Charts with eligible integer transforms require Z3 on PATH or VIZ_Z3.
Plot DATA is Arrow IPC (.arrow, .arrows) or JSON with an array of rows or {"rows":[...],"categories":[...]}.
Rows may be arrays or named objects. Omitted counts include nulls and filtered rows.
Append --json-chart to plot or plot-db for the complete bound chart.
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
        ["graph", file, name] => {
            let unit = targets::Unit::load(file)?;
            return Ok(result(json!(visual_graph(
                &unit.program,
                &unit.report.facts,
                name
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
        ["plan-db" | "compute-db", _, _]
        | ["render-db" | "web-db", _, _, _]
        | ["kernel-db", _]
        | ["rules"]
        | ["rules", _]
        | ["plot-db", _, _]
        | ["plot-db", _, _, "--json-chart"]
        | ["list", ..]
        | ["show", ..]
        | ["callers", ..]
        | ["eval", ..]
        | ["preview", ..]
        | ["apply", ..]
        | ["review", ..]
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
    let mut store = Store::open(db)?;
    let value = match args {
        ["plan-db" | "compute-db", name, data] | ["render-db", name, data, _] => {
            let action = match args[0] {
                "plan-db" => device::Action::Plan,
                "compute-db" => device::Action::Compute,
                _ => device::Action::Render(args[3]),
            };
            device::run(&targets::Unit::stored(&store, name)?, name, data, action)?
        }
        ["web-db", name, data, dest] => {
            web::export_unit(targets::Unit::stored(&store, name)?, name, data, dest)?
        }
        ["kernel-db", name] => targets::Unit::stored(&store, name)?.describe(name)?,
        ["rules"] | ["rules", _] => {
            let s = store.snapshot(args.get(1).map(|r| rev(r)).transpose()?)?;
            json!({"revision":s.revision,"rules":s.rules})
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
        ["review", patch_path, chart, data] => {
            let patch: Patch = serde_json::from_str(&read(patch_path)?).map_err(json_error)?;
            store.preview(&patch)?;
            let before = store.snapshot(None)?;
            let after = store.proposal(&patch)?;
            review::compare(&before, &after, chart, data)?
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
            json!({"revision":s.revision,"checked":report.checked,"laws":report.laws,"proofs":proofs,"visual_evidence":evidence,"targets":targets})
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
                if let Body::Chart(plot) = &d.body {
                    v["fields"] = json!(editor::fields(&s.program, &s.facts, n)?);
                    v["performance"] = json!(plot.performance);
                    v["linked_source"] = json!(render(&stdlib::closure(&s.program, n)?));
                }
                if matches!(d.body, Body::Chart(_) | Body::Kernel(_)) {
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
                .filter(|k| a.rules.get(*k) != b.rules.get(*k))
                .collect::<std::collections::BTreeSet<_>>();
            let mut visual = serde_json::Map::new();
            for n in &affected {
                if let (Ok(before), Ok(after)) = (
                    visual_graph(&a.program, &a.facts, n),
                    visual_graph(&b.program, &b.facts, n),
                ) {
                    visual.insert(
                        n.clone(),
                        json!(
                            classify_changes(&before, &after)
                                .into_iter()
                                .filter(|c| c.change != ChangeKind::Unchanged)
                                .collect::<Vec<_>>()
                        ),
                    );
                }
            }
            json!({"from":a.revision,"to":b.revision,"edited":edited,"affected":affected,"visual_rules":rules,"visual_changes":visual})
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
