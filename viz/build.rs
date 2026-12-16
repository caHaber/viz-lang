use std::{
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};
use viz_lang_compiler::{
    compile, render,
    stdlib::{self, LayoutOp},
};

// Build the same compatibility key on both sides of the standalone export.
// File names are relative and sorted. The source checkout and build host
// never enter the key. Changes to the embedded library matter independently
// of changes to the checker.
fn runtime_id(output: &Path) {
    use sha2::{Digest, Sha256};
    fn collect(path: &Path, files: &mut Vec<(String, String)>) {
        if path.is_dir() {
            for entry in fs::read_dir(path).expect("read runtime tree") {
                let child = entry.expect("read runtime entry").path();
                if child.is_dir()
                    || matches!(
                        child.extension().and_then(|s| s.to_str()),
                        Some("rs" | "wgsl" | "viz")
                    )
                {
                    collect(&child, files);
                }
            }
        } else {
            let key = path
                .to_str()
                .expect("UTF-8 runtime path")
                .replace('\\', "/");
            files.push((
                key,
                format!(
                    "{:x}",
                    Sha256::digest(fs::read(path).expect("read runtime source"))
                ),
            ));
        }
    }
    let mut files = Vec::new();
    for path in [
        "src",
        "build.rs",
        "Cargo.toml",
        "../compiler/std",
        "../arrow/src",
        "../arrow/Cargo.toml",
        "../arrow/fixtures/normalized.arrows",
        "examples/basin_path.viz",
        "examples/coastal_speed.viz",
        "examples/flow.viz",
        "examples/flow_speed.viz",
        "examples/plume_profile.viz",
        "examples/ridge-profile.viz",
        "examples/shelf_profile.viz",
        "examples/signal/study.viz",
        "examples/signal/delayed.json",
        "examples/signal/request.json",
        "examples/volume/plume.json",
        "examples/volume/strata.json",
    ] {
        println!("cargo:rerun-if-changed={path}");
        collect(Path::new(path), &mut files);
    }
    files.sort();
    let stamp =
        viz_lang_compiler::hash(&("viz-lang:runtime@1", &*viz_lang_compiler::CHECKER, files));
    println!("cargo:rustc-env=VIZ_RUNTIME_ID={stamp}");
    fs::write(output.join("runtime.id"), stamp).expect("write runtime identity");
}

fn main() {
    println!("cargo:rerun-if-changed=../compiler/std");
    for file in [
        "src/flight.rs",
        "src/flight_plan.rs",
        "src/pair.rs",
        "src/compare.rs",
        "src/contour.rs",
        "src/lib.rs",
        "src/plane.rs",
        "src/signal.rs",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
    let flight_implementation = viz_lang_compiler::hash(&[
        include_str!("src/flight.rs"),
        include_str!("src/flight_plan.rs"),
    ]);
    println!("cargo:rustc-env=VIZ_FLIGHT_IMPLEMENTATION={flight_implementation}");
    let pair_implementation = viz_lang_compiler::hash(&[
        include_str!("src/pair.rs"),
        include_str!("src/compare.rs"),
        include_str!("src/lib.rs"),
        include_str!("src/plane.rs"),
    ]);
    println!("cargo:rustc-env=VIZ_PAIR_IMPLEMENTATION={pair_implementation}");
    let contour_implementation = viz_lang_compiler::hash(&include_str!("src/contour.rs"));
    println!("cargo:rustc-env=VIZ_CONTOUR_IMPLEMENTATION={contour_implementation}");
    let signal_implementation = viz_lang_compiler::hash(&include_str!("src/signal.rs"));
    println!("cargo:rustc-env=VIZ_SIGNAL_IMPLEMENTATION={signal_implementation}");
    let program = stdlib::layout_program().expect("resolve reference layout");
    let mut generated = compile(&render(&program)).expect("compile reference layout");
    // Embed the IDs of the actual compiled closures. Checking a fixture uses
    // these constants without reparsing the standard library on the hot path.
    generated.push_str(
        "\nfn compiled_layout_id(op: viz_lang_compiler::stdlib::LayoutOp) -> &'static str {\n",
    );
    generated.push_str("use viz_lang_compiler::stdlib::LayoutOp;\nmatch op {\n");
    for op in LayoutOp::ALL {
        let fact = op.fact().expect("check reference layout identity");
        writeln!(generated, "LayoutOp::{op:?} => {:?},", fact.id).unwrap();
    }
    generated.push_str("}\n}\n");
    let output = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo build output directory"));
    runtime_id(&output);
    fs::write(output.join("layout.rs"), generated).expect("write compiled reference layout");
    let pearson =
        stdlib::linked("stats", "pearson_from_centered").expect("resolve Pearson finalizer");
    let facts = viz_lang_compiler::verify(&pearson)
        .expect("check Pearson finalizer")
        .facts;
    let mut generated = compile(&render(&pearson)).expect("compile Pearson finalizer");
    writeln!(
        generated,
        "pub(super) const PEARSON_ID: &str = {:?};",
        facts["pearson_from_centered"].id
    )
    .unwrap();
    fs::write(output.join("signal_reference.rs"), generated)
        .expect("write checked Pearson finalizer");

    let helpers = [
        ("TYPE7_ID", "type7_interpolate"),
        ("SAMPLE_SD_ID", "sample_sd_from_norm"),
        ("SAMPLE_SE_ID", "sample_se_from_norm"),
        ("MINIMUM_ID", "minimum_pair"),
        ("MAXIMUM_ID", "maximum_pair"),
    ];
    let mut summary = viz_lang_compiler::Program::new();
    for (_, symbol) in helpers {
        summary
            .extend(stdlib::linked("stats", symbol).expect("resolve reference summary finalizer"));
    }
    let facts = viz_lang_compiler::verify(&summary)
        .expect("check reference finalizers")
        .facts;
    let mut generated = compile(&render(&summary)).expect("compile reference finalizers");
    for (constant, symbol) in helpers {
        writeln!(
            generated,
            "pub const {constant}: &str = {:?};",
            facts[symbol].id
        )
        .unwrap();
    }
    fs::write(output.join("reference_summary.rs"), generated)
        .expect("write compiled reference finalizers");

    let isoline = [
        ("ISOLINE_FRACTION_ID", "isoline_fraction"),
        ("ISOLINE_DETERMINANT_ID", "isoline_determinant"),
    ];
    let mut contours = viz_lang_compiler::Program::new();
    for (_, symbol) in isoline {
        contours
            .extend(stdlib::linked("geometry", symbol).expect("resolve checked isoline helper"));
    }
    let facts = viz_lang_compiler::verify(&contours)
        .expect("check isoline helpers")
        .facts;
    let mut generated = compile(&render(&contours)).expect("compile checked isoline helpers");
    for (constant, symbol) in isoline {
        writeln!(
            generated,
            "pub const {constant}: &str = {:?};",
            facts[symbol].id
        )
        .unwrap();
    }
    fs::write(output.join("contour_field.rs"), generated).expect("write compiled isoline helpers");

    // The scene gallery and native volume commands sample the same checked
    // standard-library closure, without one JS/Wasm call per grid cell.
    build_flow_reference(&output);
    build_linked_normalization(&output);

    let field = stdlib::linked("geometry", "thermal_plume").expect("resolve thermal field");
    let facts = viz_lang_compiler::verify(&field)
        .expect("verify thermal field")
        .facts;
    let mut generated = compile(&render(&field)).expect("compile thermal field");
    writeln!(
        generated,
        "pub const THERMAL_FIELD_ID: &str = {:?};",
        facts["thermal_plume"].id
    )
    .unwrap();
    fs::write(output.join("volume_field.rs"), generated).expect("write compiled thermal field");
}

fn build_flow_reference(output: &std::path::Path) {
    use viz_lang_compiler::FlowField;
    const SOURCE: &str = "examples/flow.viz";
    println!("cargo:rerun-if-changed={SOURCE}");
    let mut program = viz_lang_compiler::parse(include_str!("examples/flow.viz"))
        .expect("resolve the bundled velocity fields");
    program
        .extend(stdlib::linked("flow", FlowField::ADVANCE).expect("resolve checked flow advance"));
    let facts = viz_lang_compiler::verify(&program)
        .expect("check CPU flow closure")
        .facts;
    let mut generated = compile(&render(&program)).expect("compile CPU flow closure");
    for (constant, name) in [
        ("ADVANCE_ID", FlowField::ADVANCE),
        ("GYRE_U_ID", "gyre_u"),
        ("GYRE_V_ID", "gyre_v"),
        ("CELL_U_ID", "cell_u"),
        ("CELL_V_ID", "cell_v"),
    ] {
        writeln!(
            generated,
            "pub(super) const {constant}: &str = {:?};",
            facts[name].id
        )
        .unwrap();
    }
    generated.push_str(
        r#"
pub(super) fn gyre(x: f64, y: f64, t: f64) -> [f64; 2] {
    [gyre_u(x, y, t), gyre_v(x, y, t)]
}
pub(super) fn cell(x: f64, y: f64, t: f64) -> [f64; 2] {
    [cell_u(x, y, t), cell_v(x, y, t)]
}
"#,
    );
    fs::write(output.join("flow_reference.rs"), generated).expect("write checked flow reference");
}

fn build_linked_normalization(output: &std::path::Path) {
    let kernel =
        viz_lang_compiler::LinkedNormalization::bundled().expect("check linked normalization");
    let code = format!(
        "pub const NORMALIZATION_ID: &str = {:?};\n#[inline] fn unit_quotient(offset: f32, span: f32) -> f32 {{ {} }}\n",
        kernel.definition_id(),
        kernel.rust_f32(),
    );
    fs::write(output.join("linked_normalization.rs"), code)
        .expect("write checked f32 normalization");
}
