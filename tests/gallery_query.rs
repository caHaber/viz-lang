use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};
use viz_lang::{Patch, Store, StudioGuard};
use viz_lang_compiler::{
    CHECKER, HistogramChart, editor, gpu_kernel, hash, parse, render, stdlib, verify, visual_graph,
};

const SOURCE: &str = r#"
fn amplitude(y:f64)->f64 { y }
chart trace(x:f64,y:f64) {
    missing reject;
    axes "Time", "Signal";
    units "s", "mV";
    line(x,amplitude(y));
}"#;
const BYTES: &[u8] = b"[[0,1],[1,3]]\n";

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = PathBuf::from("target").join(format!(
            "gallery-query-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("gallery-data")).unwrap();
        fs::write(root.join("gallery-data/trace.json"), BYTES).unwrap();
        Self { root }
    }

    fn index(&self, value: &Value) -> PathBuf {
        let path = self.root.join("input.json");
        fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
        path
    }

    fn gallery(&self, path: &Path, args: &[&str]) -> Output {
        let actual = Command::new(env!("CARGO_BIN_EXE_viz"))
            .arg("--db")
            .arg(self.root.join("must-not-exist.sqlite"))
            .arg("gallery")
            .arg(path)
            .args(args)
            .output()
            .unwrap();
        assert!(!self.root.join("must-not-exist.sqlite").exists());
        actual
    }

    fn run(&self, path: &Path, args: &[&str], ok: bool) -> Value {
        let actual = self.gallery(path, args);
        assert_eq!(
            actual.status.success(),
            ok,
            "{}",
            String::from_utf8_lossy(&actual.stderr)
        );
        if ok {
            assert!(actual.stderr.is_empty());
            serde_json::from_slice(&actual.stdout).unwrap()
        } else {
            assert!(actual.stdout.is_empty());
            serde_json::from_slice(&actual.stderr).unwrap()
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

fn chart_record(source: &str, name: &str) -> Value {
    let program = parse(source).unwrap();
    let report = verify(&program).unwrap();
    let graph = visual_graph(&program, &report.facts, name).unwrap();
    let groups = graph.dependency_groups.as_ref().unwrap().clone();
    let dependencies = [
        ("data", groups.data),
        ("layout", groups.layout),
        ("eligible_device", groups.eligible_device.dependencies),
        ("presentation", groups.presentation),
    ]
    .into_iter()
    .map(|(name, group)| {
        (
            name.into(),
            json!({"key":group.key,"definitions":group.definitions}),
        )
    })
    .collect::<serde_json::Map<_, _>>();
    let fields = editor::fields(&program, &report.facts, name)
        .unwrap()
        .into_iter()
        .map(|f| json!({"id":f.id,"hash":f.hash,"label":f.label,"control":f.control}))
        .collect::<Vec<_>>();
    let parameters = program[name]
        .params
        .iter()
        .map(|param| json!({"name":param.name,"ty":param.ty.to_string()}))
        .collect::<Vec<_>>();
    json!({
        "name":name,"id":report.facts[name].id,"kind":"chart","source":source,
        "parameters":parameters,
        "fields":fields,"mark":graph.nodes["presentation/kind"].metadata,
        "missing":"reject","units":graph.nodes["presentation/units"].metadata["units"],
        "dependencies":dependencies,
    })
}

fn example() -> Value {
    json!({
        "id":"studio-trace","title":"Signal trace","route":"/studio#trace",
        "offline":"./viz-lang-Studio.html#trace","library":["viz::cartesian_domain_endpoint"],
        "context":"Synthetic observations","command":"not-a-program --never-execute",
        "input":{"kind":"rows","rows":2,"unused_provenance":"omitted from list"},
        "programs":[chart_record(SOURCE,"trace")],
        "assets":[{"label":"Numeric observations","href":"./gallery-data/trace.json",
                   "bytes":BYTES.len(),"sha256":format!("{:x}",Sha256::digest(BYTES))}],
    })
}

fn index(example: Value) -> Value {
    json!({"format":"viz-lang:gallery@1","checker":&*CHECKER,"examples":[example]})
}

#[test]
fn list_detail_and_single_record_keep_distinct_verification_scopes() {
    let files = Fixture::new();
    let study = example();
    let path = files.index(&index(study.clone()));
    let overview = files.run(&path, &[], true);
    assert_eq!(overview["verification"]["scope"], "index_only");
    assert_eq!(overview["verification"]["checker_matches"], true);
    let brief = &overview["examples"][0];
    assert_eq!(brief["id"], "studio-trace");
    assert_eq!(brief["marks"], json!(["line"]));
    assert_eq!(brief["data"]["input"], json!({"kind":"rows","rows":2}));
    assert!(brief.get("programs").is_none() && brief.get("command").is_none());
    assert_eq!(
        files.run(&path, &["unknown"], false)["code"],
        "E_GALLERY_UNKNOWN"
    );
    assert_eq!(
        files.run(&path, &["--assets"], false)["code"],
        "E_GALLERY_FORMAT"
    );

    let item = files.run(&path, &["studio-trace"], true);
    assert_eq!(item["example"], study);
    assert_eq!(
        item["verification"],
        json!({
            "scope":"checked_source","programs_checked":1,"assets":"unchecked","assets_checked":0,
            "execution":"none",
        })
    );
    let checked = files.run(&path, &["studio-trace", "--assets"], true);
    assert_eq!(checked["verification"]["assets"], "length_and_sha256");
    assert_eq!(checked["verification"]["assets_checked"], 1);

    let record = json!({"format":"viz-lang:gallery-example@1","checker":&*CHECKER,"example":study});
    let path = files.index(&record);
    assert_eq!(files.run(&path, &[], true), item);
    assert_eq!(files.run(&path, &["--assets"], true), checked);

    let mut asset_only = record;
    asset_only["example"]["programs"] = json!([]);
    let query = files.run(&files.index(&asset_only), &["--assets"], true);
    assert_eq!(query["verification"]["scope"], "metadata_only");
    assert_eq!(query["verification"]["programs_checked"], 0);
    assert_eq!(query["verification"]["assets_checked"], 1);
}

#[test]
fn stale_checker_or_program_facts_are_reported_field_by_field() {
    let files = Fixture::new();
    let mut input = index(example());
    input["checker"] = json!("0".repeat(64));
    let path = files.index(&input);
    assert_eq!(
        files.run(&path, &[], true)["verification"]["checker_matches"],
        false
    );
    let stale = files.run(&path, &["studio-trace"], false);
    assert_eq!(stale["code"], "E_GALLERY_STALE");
    assert_eq!(stale["details"]["field"], "checker");

    for (field, change) in [
        ("id", ("/id", json!("0".repeat(64)))),
        ("parameters[0].ty", ("/parameters/0/ty", json!("F64"))),
        ("fields[0].hash", ("/fields/0/hash", json!("0".repeat(64)))),
        (
            "dependencies.layout.key",
            ("/dependencies/layout/key", json!("0".repeat(64))),
        ),
        (
            "dependencies.data.definitions",
            ("/dependencies/data/definitions", json!({"tampered":"0"})),
        ),
        ("units", ("/units", json!(["s", "V", ""]))),
        ("missing", ("/missing", json!("drop"))),
        ("mark", ("/mark", json!("scatter"))),
        (
            "source.closure",
            (
                "/source",
                json!(format!("fn unrelated()->bool {{true}} {SOURCE}")),
            ),
        ),
    ] {
        let mut changed = example();
        *changed["programs"][0].pointer_mut(change.0).unwrap() = change.1;
        let result = files.run(&files.index(&index(changed)), &["studio-trace"], false);
        assert_eq!(result["code"], "E_GALLERY_STALE", "{field}: {result}");
        assert_eq!(result["details"]["field"], field);
    }
    let mut invalid = example();
    invalid["programs"][0]["source"] = json!("chart trace(:)");
    let result = files.run(&files.index(&index(invalid)), &["studio-trace"], false);
    assert_eq!(result["code"], "E_GALLERY_PROGRAM");
    assert_eq!(result["details"]["diagnostic"]["code"], "E_PARSE");

    let mut duplicate = index(example());
    duplicate["examples"]
        .as_array_mut()
        .unwrap()
        .push(example());
    assert_eq!(
        files.run(&files.index(&duplicate), &[], false)["code"],
        "E_GALLERY_FORMAT"
    );
}

#[test]
fn original_asset_checks_are_opt_in_and_path_confined() {
    let files = Fixture::new();
    let path = files.index(&index(example()));
    let asset = files.root.join("gallery-data/trace.json");
    fs::write(&asset, vec![b'x'; BYTES.len()]).unwrap();
    assert_eq!(
        files.run(&path, &["studio-trace"], true)["verification"]["assets"],
        "unchecked"
    );
    let error = files.run(&path, &["studio-trace", "--assets"], false);
    assert_eq!(error["code"], "E_GALLERY_ASSET");
    assert!(error["message"].as_str().unwrap().contains("SHA-256"));
    fs::write(&asset, b"").unwrap();
    let error = files.run(&path, &["studio-trace", "--assets"], false);
    assert!(error["message"].as_str().unwrap().contains("length"));

    for invalid in [
        "./gallery-data/../trace.json",
        "./gallery-data/sub/trace.json",
        "https://example.test/trace.json",
    ] {
        let mut changed = example();
        changed["assets"][0]["href"] = json!(invalid);
        let path = files.index(&index(changed));
        assert_eq!(
            files.run(&path, &["studio-trace", "--assets"], false)["code"],
            "E_GALLERY_ASSET"
        );
    }

    #[cfg(unix)]
    {
        fs::remove_file(&asset).unwrap();
        let elsewhere = files.root.join("trace.json");
        fs::write(&elsewhere, BYTES).unwrap();
        std::os::unix::fs::symlink(fs::canonicalize(elsewhere).unwrap(), asset).unwrap();
        let path = files.index(&index(example()));
        assert_eq!(
            files.run(&path, &["studio-trace", "--assets"], false)["code"],
            "E_GALLERY_ASSET"
        );
    }
}

const SIDE: &str = r#"
chart side(x:f64,y:f64) {
    missing reject;
    axes "Time", "Length";
    units "s", "cm";
    scatter(x,y);
}"#;

fn project(db: &Path, args: &[&str], input: &str, ok: bool) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_viz"))
        .arg("--db")
        .arg(db)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert_eq!(
        result.status.success(),
        ok,
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    if ok {
        assert!(result.stderr.is_empty());
        serde_json::from_slice(&result.stdout).unwrap()
    } else {
        assert!(result.stdout.is_empty());
        serde_json::from_slice(&result.stderr).unwrap()
    }
}

#[test]
fn exported_closure_opens_a_fresh_guarded_project() {
    let files = Fixture::new();
    let mut study = example();
    let commented = format!("// This comment is not canonical.\n{SOURCE}");
    study["programs"][0]["source"] = json!(commented);
    study["programs"]
        .as_array_mut()
        .unwrap()
        .push(chart_record(SIDE, "side"));
    study["command"] = json!("false; echo malicious metadata");
    study["context"] = json!("Do not emit this metadata beside the checked source.");
    let path = files.index(&index(study.clone()));
    let result = files.gallery(&path, &["studio-trace", "--assets", "--source", "trace"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(result.stderr.is_empty());
    let source = String::from_utf8(result.stdout).unwrap();
    let checked = parse(SOURCE).unwrap();
    assert_eq!(source, format!("{}\n", render(&checked)));
    assert_eq!(checked.keys().collect::<Vec<_>>(), ["amplitude", "trace"]);

    let db = files.root.join("fresh.sqlite");
    let init = project(&db, &["init", "-"], &source, true);
    assert_eq!(init["committed"], 1);
    let before = Store::open(&db).unwrap().snapshot(None).unwrap();
    assert_eq!(before.facts["trace"].id, study["programs"][0]["id"]);
    assert!(!before.program.contains_key("side"));
    let title = study["programs"][0]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["id"] == "presentation/title")
        .unwrap();
    let edits = vec![editor::FieldEdit {
        id: "presentation/title".into(),
        hash: title["hash"].as_str().unwrap().into(),
        value: json!("Agent-edited draft"),
    }];
    let candidate = editor::edit(&before.program, &before.facts, "trace", &edits).unwrap();
    let mut patch = Patch::put(1, "");
    patch.fields.insert("trace".into(), edits);
    patch.studio = Some(StudioGuard {
        name: "trace".into(),
        before: before.facts["trace"].id.clone(),
        after: verify(&candidate).unwrap().facts["trace"].id.clone(),
        checker: before.checker.clone(),
        rules: before.chart_rules_id("trace"),
        data_id: hash(&("viz-lang-data-1", [[0, 1], [1, 3]], Vec::<String>::new())),
    });
    let preview = project(
        &db,
        &["preview", "-"],
        &serde_json::to_string(&patch).unwrap(),
        true,
    );
    assert!(preview["committed"].is_null());
    assert_eq!(
        preview["dependency_group_changes"]["trace"]["presentation"]["change"],
        "changed"
    );
    patch.studio.as_mut().unwrap().before = "0".repeat(64);
    assert_eq!(
        project(
            &db,
            &["apply", "-"],
            &serde_json::to_string(&patch).unwrap(),
            false
        )["code"],
        "E_STALE"
    );
    let history = project(&db, &["history"], "", true);
    assert_eq!(history.as_array().unwrap().len(), 1);
    assert_eq!(
        Store::open(&db).unwrap().snapshot(None).unwrap().facts["trace"].id,
        before.facts["trace"].id
    );
}

#[test]
fn source_refuses_modified_code_or_a_stale_sibling_without_partial_output() {
    let files = Fixture::new();
    let single =
        json!({"format":"viz-lang:gallery-example@1","checker":&*CHECKER,"example":example()});
    let result = files.gallery(&files.index(&single), &["--source", "trace"]);
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        format!("{}\n", render(&parse(SOURCE).unwrap()))
    );

    let mut index = index(example());
    index["examples"][0]["programs"]
        .as_array_mut()
        .unwrap()
        .push(chart_record(SIDE, "side"));
    index["examples"][0]["programs"][1]["fields"][0]["hash"] = json!("0".repeat(64));
    let path = files.index(&index);
    assert_eq!(
        files.run(&path, &["studio-trace", "--source", "trace"], false)["details"]["field"],
        "fields[0].hash"
    );
    index["examples"][0]["programs"]
        .as_array_mut()
        .unwrap()
        .pop();
    index["examples"][0]["programs"][0]["source"] =
        json!(SOURCE.replace("->f64 { y }", "->f64 { y + 1.0 }"));
    let path = files.index(&index);
    assert_eq!(
        files.run(&path, &["studio-trace", "--source", "trace"], false)["details"]["field"],
        "id"
    );

    let path = files.index(&single);
    assert_eq!(
        files.run(&path, &["--source", "unknown"], false)["code"],
        "E_GALLERY_UNKNOWN"
    );
    let mut stale = single;
    stale["checker"] = json!("0".repeat(64));
    assert_eq!(
        files.run(&files.index(&stale), &["--source", "trace"], false)["details"]["field"],
        "checker"
    );
    assert!(!files.root.join("fresh.sqlite").exists());
}

#[test]
fn mark_and_unit_filters_conjoin_on_one_chart() {
    let files = Fixture::new();
    let mut study = example();
    study["programs"]
        .as_array_mut()
        .unwrap()
        .push(chart_record(SIDE, "side"));
    let path = files.index(&index(study));
    let matching = files.run(&path, &["--mark", "scatter", "--unit", "cm"], true);
    assert_eq!(matching["filters"], json!({"mark":"scatter","unit":"cm"}));
    assert_eq!(matching["examples"][0]["id"], "studio-trace");
    assert_eq!(matching["verification"]["scope"], "index_only");
    for args in [
        ["--mark", "scatter", "--unit", "mV"],
        ["--mark", "scatter", "--unit", "CM"],
        ["--mark", "scatter", "--unit", "Length"],
    ] {
        assert_eq!(files.run(&path, &args, true)["examples"], json!([]));
    }
    assert_eq!(
        files.run(&path, &["--mark", "Scatter"], false)["code"],
        "E_GALLERY_FORMAT"
    );
    assert_eq!(
        files.run(&path, &["studio-trace", "--unit", "cm"], false)["code"],
        "E_GALLERY_FORMAT"
    );
}

#[test]
fn dependency_signature_and_capability_filters_return_exact_compact_matches() {
    let files = Fixture::new();
    let mut study = example();
    study["library"] = json!(["viz::cartesian_domain_endpoint", "stats::spatial_tick_step"]);
    study["actions"] = json!(["time"]);
    study["assets"][0]["href"] = json!("./gallery-data/trace.arrows");
    study["programs"].as_array_mut().unwrap().push(chart_record(
        &SIDE
            .replace("y:f64", "other:f64")
            .replace("scatter(x,y)", "scatter(x,other)"),
        "side",
    ));
    let mut assets_only = study.clone();
    assets_only["id"] = json!("asset-example");
    assets_only["programs"] = json!([]);
    assets_only.as_object_mut().unwrap().remove("actions");
    let mut index = index(study);
    index["examples"].as_array_mut().unwrap().push(assets_only);
    let path = files.index(&index);
    let result = files.run(
        &path,
        &[
            "--depends",
            "stats::spatial_tick_step",
            "--module",
            "stats",
            "--param",
            "y:f64",
            "--capability",
            "arrow-ipc",
            "--action",
            "time",
        ],
        true,
    );
    assert_eq!(result["verification"]["scope"], "index_only");
    assert_eq!(result["filters"]["param"], json!({"name":"y","ty":"f64"}));
    assert_eq!(result["examples"].as_array().unwrap().len(), 1);
    let hit = &result["examples"][0];
    assert_eq!(hit["matched_programs"], json!(["trace"]));
    assert_eq!(
        hit["matched_dependencies"],
        json!(["stats::spatial_tick_step"])
    );
    assert_eq!(hit["actions"], json!(["time"]));
    assert!(hit.get("programs").is_none());
    assert!(hit.get("command").is_none());

    for args in [
        vec!["--param", "y:f64", "--mark", "scatter"],
        vec!["--param", "y:i64"],
        vec!["--depends", "stats::spatial_tick_step_extra"],
        vec!["--module", "sta"],
        vec!["--depends", "stats::spatial_tick_step", "--module", "viz"],
        vec!["--capability", "sampled-input"],
        vec!["--action", "brush"],
    ] {
        assert_eq!(
            files.run(&path, &args, true)["examples"],
            json!([]),
            "{args:?}"
        );
    }
    for (field, value) in [
        ("depends", "spatial_tick_step"),
        ("depends", "std::stats::spatial_tick_step"),
        ("module", "stats::"),
        ("param", "y"),
        ("param", "y:F64"),
        ("param", "x:f32"),
        ("capability", "gpu"),
        ("action", "rotate"),
    ] {
        let flag = format!("--{field}");
        let error = files.run(&path, &[&flag, value], false);
        assert_eq!(error["code"], "E_GALLERY_FORMAT");
        assert_eq!(error["details"]["field"], field);
    }
    for args in [
        vec!["--param", "x:f64", "--param", "y:f64"],
        vec!["studio-trace", "--param", "y:f64"],
        vec!["--capability", "--action", "time"],
    ] {
        assert_eq!(files.run(&path, &args, false)["code"], "E_GALLERY_FORMAT");
    }
}

#[test]
fn surface_discovery_exposes_replay_and_cost_without_claiming_a_render() {
    let files = Fixture::new();
    let mut study = example();
    study["actions"] = json!(["surface", "orbit"]);
    study["surface"] = json!({
        "profile":"viz-lang:volume-surface@1","grid":"abc","scene":"strata","value_units":"°C",
        "request":{"style":"surface","expected_identity":"frame","view":{"threshold":15.0}},
        "plan":{"surface":{"algorithm":"surface_nets","point_bytes":2048,"edge_bytes":244,"indirect_bytes":16,"depth_bytes":1024}}
    });
    let filters = ["--capability", "volume-surface", "--action", "surface"];
    let result = files.run(&files.index(&index(study.clone())), &filters, true);
    assert_eq!(result["verification"]["scope"], "index_only");
    let brief = &result["examples"][0]["surface"];
    assert_eq!(brief["request"], study["surface"]["request"]);
    assert_eq!(brief["point_bytes"], 2048);
    assert!(brief.get("plan").is_none());
    for field in ["style", "expected_identity"] {
        let mut incomplete = study.clone();
        incomplete["surface"]["request"]
            .as_object_mut()
            .unwrap()
            .remove(field);
        let result = files.run(&files.index(&index(incomplete)), &filters, true);
        assert_eq!(result["examples"], json!([]));
    }
}

#[test]
fn projection_density_discovery_needs_a_checked_cell_and_exposes_costs() {
    let files = Fixture::new();
    let mut study = example();
    study["actions"] = json!(["brush", "density", "follow"]);
    study["projection_density"] = json!({
        "abi":"viz-lang:linked-density@1", "side":32,"cell":[16,24],
        "bytes":8216,"shaderHash":"shader","counted":false,
        "route":"/studio?density=16,24#braid","cellInspectionBytes":12,
        "automaticReadbackBytes":0
    });
    let filters = ["--capability", "projection-density", "--action", "density"];
    let result = files.run(&files.index(&index(study.clone())), &filters, true);
    assert_eq!(result["verification"]["scope"], "index_only");
    let brief = &result["examples"][0]["projection_density"];
    assert_eq!(brief["cell"], json!([16, 24]));
    assert_eq!(brief["resident_bytes"], 8216);
    assert_eq!(brief["cell_inspection_bytes"], 12);
    assert_eq!(brief["automatic_readback_bytes"], 0);
    assert_eq!(brief["counted"], false);
    assert_eq!(brief["route"], study["projection_density"]["route"]);
    for cell in [
        json!([32, 0]),
        json!([-1, 12]),
        json!([2.25, 4]),
        json!(null),
    ] {
        let mut incomplete = study.clone();
        incomplete["projection_density"]["cell"] = cell;
        let result = files.run(&files.index(&index(incomplete)), &filters, true);
        assert_eq!(result["examples"], json!([]));
    }
}

fn cloud_replay(density: bool) -> (Value, Value, String) {
    let source = "pub chart cloud(x:f64,y:f64,z:f64) {
        compute gpu; missing reject;
        link { projection x, y; histogram z, 28; }
        axes \"X\", \"Y\", \"Z\";
        units \"km\", \"km\", \"m\";
        scatter3d(x,y,z);
    }";
    let producer = parse(source).unwrap();
    let report = verify(&producer).unwrap();
    let kernel = gpu_kernel(&producer, &report.facts, "cloud").unwrap();
    let plan = kernel.plan_linked_rows(&producer["cloud"], 2401).unwrap();
    let standard = stdlib::linked("charts", "brush_fraction").unwrap();
    let compile = |counted| {
        if density {
            HistogramChart::compile_density_line(&plan, counted, &standard, "brush_fraction")
        } else {
            HistogramChart::compile(&plan, counted, &standard, "brush_fraction")
        }
        .unwrap()
    };
    let mut study = example();
    study["id"] = json!("studio-cloud");
    study["route"] = json!("/studio#cloud");
    study["offline"] = json!("./viz-lang-Studio.html#cloud");
    study["input"] = json!({"kind":"dense","generator":"cloud","rows":2401});
    study["programs"] = json!([chart_record(source, "cloud")]);
    (
        study,
        compile(false).description(),
        compile(true).id().to_owned(),
    )
}

#[test]
fn histogram_chart_discovery_checks_replay_and_revalidates_its_checked_port() {
    let files = Fixture::new();
    let (mut study, mut replay, native_id) = cloud_replay(false);
    let command = "viz stream-review cloud.viz cloud cloud.arrows 2401 --brush 0 0 0.5 1 --slice 0 1 --brush-fraction --fraction-bin 8";
    replay.as_object_mut().unwrap().extend(
        json!({
            "producer_chart":"cloud","bin":8,"brush":[0,0,0.5,1],"slice":[0,1],
            "route":"/studio?fraction=8#cloud","offline":"./viz-lang-Studio.html?fraction=8#cloud",
            "asset":{"kind":"dense","generator":"cloud","file":"cloud.arrows"},
            "command":command,"native_recipe_id":native_id
        })
        .as_object()
        .unwrap()
        .clone(),
    );
    study["actions"] = json!(["brush", "fraction"]);
    study["histogram_chart"] = replay;
    let path = files.index(&index(study.clone()));
    for filters in [
        vec!["--action", "fraction"],
        vec!["--capability", "histogram-chart", "--action", "fraction"],
    ] {
        let result = files.run(&path, &filters, true);
        assert_eq!(result["verification"]["scope"], "index_only");
        let chart = &result["examples"][0]["histogram_chart"];
        assert_eq!(chart["bin"], 8);
        assert_eq!(chart["bins"], 28);
        assert_eq!(chart["producer_counted"], false);
        assert_eq!(chart["automatic_readback_bytes"], 0);
        assert_eq!(chart["native_recipe_id"], native_id);
        assert_eq!(chart["command"], command);
    }
    let detail = files.run(&path, &["studio-cloud"], true);
    assert_eq!(detail["verification"]["execution"], "none");
    assert_eq!(
        detail["example"]["histogram_chart"],
        study["histogram_chart"]
    );

    for (field, value) in [
        ("bin", json!(28)),
        ("brush", json!([0, 0, 0.45, 1])),
        ("route", json!("/studio?density=8#cloud")),
        ("command", json!("viz arbitrary")),
        ("automaticReadbackBytes", json!(24)),
    ] {
        let mut malformed = study.clone();
        malformed["histogram_chart"][field] = value;
        let path = files.index(&index(malformed));
        let result = files.run(&path, &["--action", "fraction"], true);
        assert_eq!(result["examples"], json!([]), "{field}");
    }
    study["histogram_chart"]["native_recipe_id"] = json!("0".repeat(64));
    let path = files.index(&index(study));
    let forged = files.run(&path, &["studio-cloud"], false);
    assert_eq!(
        forged["details"]["field"],
        "histogram_chart.native_recipe_id"
    );
}

#[test]
fn paired_density_search_rejects_an_inconsistent_comparison() {
    let files = Fixture::new();
    let (mut study, mut replay, native_id) = cloud_replay(true);
    let command = "viz stream-review cloud.viz cloud cloud.arrows 2401 --brush 0 0 0.5 1 --slice 0 1 --density-line row 10 --fraction-bin 14 --fraction-counts";
    study["actions"] = json!(["brush", "density", "density-line", "compare-lines"]);
    study["projection_density"] = json!({
        "abi":"viz-lang:linked-density@1", "side":32,"cell":[14,10],
        "bytes":8216,"shaderHash":replay["densityLine"]["shaderHash"],"counted":false,
        "cellInspectionBytes":12,"automaticReadbackBytes":0
    });
    replay.as_object_mut().unwrap().extend(
        json!({
            "producer_chart":"cloud","bin":14,"cell":[14,10],"direction":"row",
            "brush":[0,0,0.5,1],"slice":[0,1],
            "route":"/studio?density=14,10&line=row#cloud",
            "offline":"./viz-lang-Studio.html?density=14,10&line=row#cloud",
            "asset":{"kind":"dense","generator":"cloud","file":"cloud.arrows"},
            "command":command,"native_recipe_id":native_id,
            "comparison":{
                "direction":"column","index":14,
                "route":"/studio?density=14,10&line=row&compareLine=column,14#cloud",
                "offline":"./viz-lang-Studio.html?density=14,10&line=row&compareLine=column,14#cloud",
                "command":format!("{command} --compare-line column 14")
            }
        }).as_object().unwrap().clone()
    );
    study["density_line"] = replay;
    let filters = ["--action", "compare-lines"];
    let result = files.run(&files.index(&index(study.clone())), &filters, true);
    assert_eq!(
        result["examples"][0]["density_line"]["comparison"],
        study["density_line"]["comparison"]
    );
    for (field, value) in [
        ("index", json!(13)),
        ("direction", json!("row")),
        ("route", json!("/studio#cloud")),
        ("offline", json!("./viz-lang-Studio.html#cloud")),
        ("command", json!(format!("{command} --compare-line row 14"))),
        ("extra", json!(true)),
    ] {
        let mut malformed = study.clone();
        malformed["density_line"]["comparison"][field] = value;
        let result = files.run(&files.index(&index(malformed)), &filters, true);
        assert_eq!(result["examples"], json!([]), "{field}");
    }
    let (_, mut histogram, native_id) = cloud_replay(false);
    histogram.as_object_mut().unwrap().extend(json!({
        "producer_chart":"cloud","bin":8,"brush":[0,0,0.5,1],"slice":[0,1],
        "route":"/studio?fraction=8#cloud","offline":"./viz-lang-Studio.html?fraction=8#cloud",
        "asset":{"kind":"dense","generator":"cloud","file":"cloud.arrows"},
        "command":"viz stream-review cloud.viz cloud cloud.arrows 2401 --brush 0 0 0.5 1 --slice 0 1 --brush-fraction --fraction-bin 8",
        "native_recipe_id":native_id
    }).as_object().unwrap().clone());
    let mut mixed = study.clone();
    mixed["actions"]
        .as_array_mut()
        .unwrap()
        .extend([json!("compare-histogram"), json!("fraction")]);
    mixed["histogram_chart"] = histogram;
    mixed["density_line"]["mixed"] = json!({
        "direction":"column","index":14,"bin":10,"brush":[0,0,0.5,1],"slice":[0,1],
        "route":"/studio?density=14,10&line=histogram&compareLine=column,14#cloud",
        "offline":"./viz-lang-Studio.html?density=14,10&line=histogram&compareLine=column,14#cloud",
        "command":"viz stream-review cloud.viz cloud cloud.arrows 2401 --brush 0 0 0.5 1 --slice 0 1 --brush-fraction --compare-line column 14 --fraction-bin 10 --fraction-counts"
    });
    let action = ["--action", "compare-histogram"];
    let path = files.index(&index(mixed.clone()));
    let found = files.run(&path, &action, true);
    assert_eq!(
        found["examples"][0]["density_line"]["mixed"],
        mixed["density_line"]["mixed"]
    );
    assert_eq!(found["examples"][0]["histogram_chart"]["bins"], 28);
    files.run(&path, &["studio-cloud"], true);
    let mut swap = mixed.clone();
    let actions = swap["actions"].as_array_mut().unwrap();
    actions.retain(|action| action != "compare-histogram");
    actions.push(json!("swap"));
    let path = files.index(&index(swap.clone()));
    let found = files.run(&path, &["--action", "swap"], true);
    assert_eq!(
        found["examples"][0]["density_line"]["mixed"],
        mixed["density_line"]["mixed"]
    );
    assert_eq!(found["examples"][0]["histogram_chart"]["bins"], 28);
    files.run(&path, &["studio-cloud"], true);
    swap["density_line"]["mixed"]["bin"] = json!(99);
    let path = files.index(&index(swap));
    assert_eq!(
        files.run(&path, &["--action", "swap"], true)["examples"],
        json!([])
    );
    files.run(&path, &["studio-cloud"], false);
    for (field, value) in [
        ("/density_line/mixed/bin", json!(14)),
        ("/density_line/mixed/index", json!(10)),
        ("/density_line/mixed/brush", json!([0, 0, 1, 1])),
        ("/density_line/mixed/route", json!("/studio#cloud")),
        (
            "/density_line/mixed/offline",
            json!("./viz-lang-Studio.html#cloud"),
        ),
        ("/density_line/mixed/command", json!(command)),
        ("/density_line/mixed", Value::Null),
        ("/histogram_chart/producerKernel", json!("a".repeat(64))),
        ("/histogram_chart", Value::Null),
    ] {
        let mut malformed = mixed.clone();
        *malformed.pointer_mut(field).unwrap() = value;
        let path = files.index(&index(malformed));
        assert_eq!(
            files.run(&path, &action, true)["examples"],
            json!([]),
            "{field}"
        );
        files.run(&path, &["studio-cloud"], false);
    }
    study["density_line"]
        .as_object_mut()
        .unwrap()
        .remove("comparison");
    let path = files.index(&index(study));
    assert_eq!(files.run(&path, &filters, true)["examples"], json!([]));
}

#[test]
fn interval_discovery_exposes_pinned_schedule_as_index_metadata() {
    let files = Fixture::new();
    let mut study = example();
    study["actions"] = json!(["interval"]);
    study["input"] = json!({"kind":"typed","rows":24,"columns":["x","y"]});
    study["tide_interval"] = json!({
        "format":"viz-lang:tide-interval@1",
        "data":"a".repeat(64),
        "gaps":[[8,10],[16,18]],
        "interval":[7,11]
    });
    let path = files.index(&index(study.clone()));
    let result = files.run(&path, &["--action", "interval"], true);
    assert_eq!(result["verification"]["scope"], "index_only");
    assert_eq!(
        result["examples"][0]["tide_interval"],
        study["tide_interval"]
    );
    let detail = files.run(&path, &["studio-trace", "--assets"], true);
    assert_eq!(detail["verification"]["tide_interval"], "index_only");
    for key in ["gaps", "interval", "data"] {
        let mut bad = study.clone();
        bad["tide_interval"][key] = match key {
            "gaps" => json!([[8, 16], [15, 17]]),
            "interval" => json!([7, 24]),
            _ => json!("unverified"),
        };
        let path = files.index(&index(bad));
        assert_eq!(
            files.run(&path, &["--action", "interval"], true)["examples"],
            json!([])
        );
        assert_eq!(
            files.run(&path, &["studio-trace"], false)["code"],
            "E_GALLERY_FORMAT"
        );
    }
}

#[test]
fn arrow_review_discovery_replays_only_the_pair_under_explicit_assets() {
    let files = Fixture::new();
    let mut study = example();
    let before = include_bytes!("../arrow/fixtures/signed.arrows");
    let mut after = before.to_vec();
    let start = after
        .windows(5)
        .position(|bytes| bytes == b"alpha")
        .unwrap();
    after[start..start + 5].copy_from_slice(b"omega");
    for (role, bytes) in [("before", before.as_slice()), ("after", after.as_slice())] {
        let name = format!("test-{role}.arrows");
        fs::write(files.root.join("gallery-data").join(&name), bytes).unwrap();
        study["assets"].as_array_mut().unwrap().push(json!({
            "href":format!("./gallery-data/{name}"),"label":format!("Buoy review · {role}"),
            "bytes":bytes.len(),"sha256":format!("{:x}",Sha256::digest(bytes)),
        }));
    }
    study["actions"] = json!(["arrow-review"]);
    let empty = json!({"count":0,"sample":[]});
    study["arrow_review"] = json!({
        "description":"One text cell changed",
        "columns":6,
        "rows":{"before":6,"after":6,"values":{"count":1,"sample":[0]},
                "missingness":empty,"added":empty,"removed":empty},
        "cells":{"values":{"count":1,"sample":[[0,5]]},"missingness":empty},
    });
    let path = files.index(&index(study.clone()));
    let discovery = files.run(&path, &["--action", "arrow-review"], true);
    assert_eq!(discovery["verification"]["scope"], "index_only");
    assert_eq!(
        discovery["examples"][0]["arrow_review"]["rows"],
        study["arrow_review"]["rows"]
    );
    assert_eq!(
        discovery["examples"][0]["arrow_review"]["assets"]["before"]["href"],
        "./gallery-data/test-before.arrows"
    );
    let detail = files.run(&path, &["studio-trace"], true);
    assert_eq!(detail["verification"]["arrow_review"], "index_only");
    let detail = files.run(&path, &["studio-trace", "--assets"], true);
    assert_eq!(
        detail["verification"]["arrow_review"],
        "counts_and_ordinals"
    );
    assert_eq!(detail["verification"]["assets_checked"], 3);

    // A plausible ordinal is still an unchecked claim without the assets.
    let mut stale = study.clone();
    stale["arrow_review"]["cells"]["values"]["sample"] = json!([[0, 4]]);
    let path = files.index(&index(stale));
    assert!(files.run(&path, &["--action", "arrow-review"], true)["examples"][0].is_object());
    assert_eq!(
        files.run(&path, &["studio-trace", "--assets"], false)["code"],
        "E_GALLERY_ASSET"
    );

    let mut wrong_role = study.clone();
    wrong_role["assets"][2]["label"] = json!("Buoy review · before");
    let path = files.index(&index(wrong_role));
    assert_eq!(
        files.run(&path, &["--action", "arrow-review"], true)["examples"],
        json!([])
    );

    fs::write(files.root.join("gallery-data/test-after.arrows"), before).unwrap();
    let path = files.index(&index(study));
    assert_eq!(
        files.run(&path, &["studio-trace", "--assets"], false)["code"],
        "E_GALLERY_ASSET"
    );
}

const JETTY: &str = r#"
chart jetty(minute:f64,level:f64) {
    missing reject;
    axes "Time", "Water level";
    units "min", "m";
    interact select;
    animate timeline by minute every 1000 ms;
    line(minute,level);
}"#;

const LAGOON: &str = r#"
chart lagoon(minute:f64,level:f64) {
    missing reject;
    axes "Time", "Water level";
    units "min", "m";
    interact select;
    animate timeline by minute every 1000 ms;
    line(minute,level);
}"#;

fn alignment_asset(files: &Fixture, filename: &str, bytes: &[u8]) -> Value {
    fs::write(files.root.join("gallery-data").join(filename), bytes).unwrap();
    json!({"label":filename,"href":format!("./gallery-data/{filename}"),
        "bytes":bytes.len(),"sha256":format!("{:x}",Sha256::digest(bytes))})
}

#[test]
fn time_alignment_discovery_and_asset_replay_preserve_evidence_boundaries() {
    let files = Fixture::new();
    let request = json!({
        "interval":[20,60],
        "left":{"chart":"jetty","rows":[[10,2],[30,4],[61,7]],"clock":"sensor-minute","budget":8},
        "right":{"chart":"lagoon","rows":[[0,1],[22,5],[60,9],[80,10]],"clock":"sensor-minute","budget":6},
    });
    let source = format!("{JETTY}\n{LAGOON}");
    let assets = [
        alignment_asset(&files, "gauges.viz", source.as_bytes()),
        alignment_asset(
            &files,
            "gauges.json",
            &serde_json::to_vec(&request).unwrap(),
        ),
    ];
    let gauges = json!({
        "id":"gauges","title":"Gauges","route":"/gauges","offline":"./viz-lang-Gauges.html",
        "library":[],"actions":["interval","follow"],"command":"viz align-time gauges.viz gauges.json",
        "input":{"kind":"time-alignment","columns":["minute","level"],"rows":[3,4],"interval":[20,60],
            "left":{"chart":"jetty","rows":3,"clock":"sensor-minute","budget":8},
            "right":{"chart":"lagoon","rows":4,"clock":"sensor-minute","budget":6}},
        "programs":[chart_record(JETTY,"jetty"),chart_record(LAGOON,"lagoon")],"assets":assets
    });
    let mut tide = example();
    tide["actions"] = json!(["interval"]);
    tide["input"] = json!({"kind":"typed","rows":24,"columns":["x","y"]});
    tide["tide_interval"] = json!({
        "format":"viz-lang:tide-interval@1","data":"a".repeat(64),"gaps":[[8,10]],"interval":[7,11]
    });
    let path = files.index(&json!({
        "format":"viz-lang:gallery@1","checker":&*CHECKER,"examples":[tide,gauges]
    }));
    let list = files.run(&path, &["--action", "interval"], true);
    assert_eq!(list["verification"]["scope"], "index_only");
    assert_eq!(list["examples"][0]["tide_interval"], tide["tide_interval"]);
    assert_eq!(list["examples"][1]["id"], "gauges");
    assert_eq!(
        list["examples"][1]["time_alignment"]["interval"],
        json!([20.0, 60.0])
    );
    assert_eq!(
        list["examples"][1]["time_alignment"]["left"],
        gauges["input"]["left"]
    );
    assert!(list["examples"][1].get("programs").is_none());
    let follow = files.run(&path, &["--action", "follow"], true);
    assert_eq!(follow["examples"][0]["id"], "gauges");
    let detail = files.run(&path, &["gauges"], true);
    assert_eq!(detail["verification"]["time_alignment"], "index_only");
    assert_eq!(detail["verification"]["assets"], "unchecked");
    let detail = files.run(&path, &["gauges", "--assets"], true);
    assert_eq!(
        detail["verification"]["time_alignment"],
        "checked_request_and_alignment"
    );
    assert_eq!(detail["verification"]["assets_checked"], 2);
    assert_eq!(detail["verification"]["execution"], "cpu_time_alignment");
    assert!(detail.get("alignment").is_none());

    let mut bad = gauges.clone();
    bad["input"]["interval"] = json!([20, 61]);
    let path = files.index(&index(bad));
    assert_eq!(
        files.run(&path, &["gauges"], true)["verification"]["time_alignment"],
        "index_only"
    );
    let error = files.run(&path, &["gauges", "--assets"], false);
    assert_eq!(error["code"], "E_GALLERY_ASSET");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("differs from gallery input")
    );

    let mut bad = gauges.clone();
    bad["input"]["right"]["clock"] = json!("wrong-clock");
    let path = files.index(&index(bad));
    assert_eq!(
        files.run(&path, &["--action", "interval"], true)["examples"],
        json!([])
    );
    assert_eq!(
        files.run(&path, &["gauges"], false)["code"],
        "E_GALLERY_FORMAT"
    );

    let mut bad = gauges.clone();
    let mut malformed_schedule = request.clone();
    malformed_schedule["left"]["rows"][1][0] = json!(10);
    bad["assets"][1] = alignment_asset(
        &files,
        "gauges.json",
        &serde_json::to_vec(&malformed_schedule).unwrap(),
    );
    let path = files.index(&index(bad));
    let error = files.run(&path, &["gauges", "--assets"], false);
    assert_eq!(error["code"], "E_GALLERY_ASSET");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("does not align")
    );

    let mut bad = gauges;
    bad["assets"][1] = alignment_asset(
        &files,
        "gauges.json",
        &serde_json::to_vec(&request).unwrap(),
    );
    bad["assets"][0] = alignment_asset(
        &files,
        "gauges.viz",
        source
            .replace("line(minute,level)", "line(minute,level + 1.0)")
            .as_bytes(),
    );
    let path = files.index(&index(bad));
    let error = files.run(&path, &["gauges", "--assets"], false);
    assert_eq!(error["code"], "E_GALLERY_ASSET");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("differs from checked charts")
    );
}
