use naga::valid::{Capabilities, ValidationFlags, Validator};
use serde_json::json;
use viz_lang_compiler::*;

const PRODUCER: &str = "
pub chart cloud(a:f64,b:f64,c:f64) {
    compute gpu; missing reject;
    link { projection x,y; histogram z, 65; }
    scatter3d(a,b,c);
}";
const CUSTOM: &str = "
pub chart invert(bin:f64,bins:f64,total:f64,selected:f64) {
    compute gpu; missing reject;
    performance { resident gpu; max_upload 0.bytes; max_readback 0.bytes; max_allocations 3; }
    rows |> mutate(fraction=selected/total)
        |> scatter((bin+0.5)/bins,1.0-fraction) when total>0.0;
}";

fn producer(source: &str, rows: usize) -> DevicePlan {
    let program = parse(source).unwrap();
    let report = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &report.facts, "cloud").unwrap();
    kernel.plan_linked_rows(&program["cloud"], rows).unwrap()
}

#[test]
fn checked_port_pins_both_ends_and_accounts_for_only_three_buffers() {
    let source = producer(PRODUCER, 1024);
    let program = parse("use std::charts::brush_fraction;").unwrap();
    let standard = HistogramChart::compile(&source, false, &program, "brush_fraction").unwrap();
    let counted = HistogramChart::compile(&source, true, &program, "brush_fraction").unwrap();
    let description = standard.description();
    assert_eq!(description["abi"], HistogramChart::ABI);
    assert_eq!(description["chart"], "brush_fraction");
    assert_eq!(description["definition"], standard.kernel().chart_id);
    assert_eq!(description["producerKernel"], source.kernel);
    assert_eq!(description["consumerKernel"], standard.kernel().id);
    assert_eq!(description["projectionAxes"], json!(["x", "y"]));
    assert_eq!(description["axis"], "z");
    assert_eq!(description["bins"], 65);
    assert_eq!(description["renderVertices"], 390);
    assert_eq!(standard.project_workgroups(), 2);
    assert_eq!(standard.packed_bytes(), 16 * 65);
    assert_eq!(standard.marks_bytes(), 16 * 65);
    assert_eq!(standard.domain_bytes(), 32);
    assert_eq!(description["storageBytes"], 32 * 65 + 32);
    assert_eq!(description["automaticReadbackBytes"], 0);
    assert_eq!(description["uploadBytes"], 0);
    assert!(description.get("transportWgsl").is_none());
    assert!(serde_json::to_value(&standard).unwrap()["kernel"]["wgsl"].is_string());

    let bin = stdlib::linked("links", "linked_bin").unwrap();
    assert_eq!(
        description["binDefinitionId"],
        verify(&bin).unwrap().facts["linked_bin"].id
    );
    assert!(standard.matches_producer(&source, false));
    assert!(counted.matches_producer(&source, true));
    assert!(!standard.matches_producer(&source, true));
    assert!(!counted.matches_producer(&source, false));
    assert_ne!(standard.id(), counted.id());
    assert_ne!(
        description["producerHistogramHash"],
        counted.description()["producerHistogramHash"]
    );
    assert_eq!(standard.transport_wgsl(), counted.transport_wgsl());
    let changed_axis = producer(&PRODUCER.replace("histogram z", "histogram x"), 1024);
    assert!(!standard.matches_producer(&changed_axis, false));
    let changed_rows = producer(PRODUCER, 1025);
    assert!(!standard.matches_producer(&changed_rows, false));
    let custom_program = parse(CUSTOM).unwrap();
    let custom = HistogramChart::compile(&source, false, &custom_program, "invert").unwrap();
    assert!(custom.matches_producer(&source, false));
    assert_ne!(custom.id(), standard.id());
    assert_ne!(custom.kernel().wgsl, standard.kernel().wgsl);
}

#[test]
fn portable_wgsl_reflects_exact_pack_project_guard_bindings() {
    let source = producer(PRODUCER, 1 << 20);
    let program = stdlib::linked("charts", "brush_fraction").unwrap();
    let chart = HistogramChart::compile(&source, true, &program, "brush_fraction").unwrap();
    let shader = naga::front::wgsl::parse_str(chart.transport_wgsl()).unwrap();
    let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&shader)
        .unwrap();
    assert_eq!(shader.entry_points.len(), 2);
    for (entry_name, workgroup, bindings) in [
        (
            HistogramChart::PACK_ENTRY,
            [128, 1, 1],
            HistogramChart::PACK_BINDINGS,
        ),
        (
            HistogramChart::GUARD_ENTRY,
            [1, 1, 1],
            HistogramChart::GUARD_BINDINGS,
        ),
    ] {
        let index = shader
            .entry_points
            .iter()
            .position(|entry| entry.name == entry_name)
            .unwrap();
        assert_eq!(shader.entry_points[index].workgroup_size, workgroup);
        let mut found: Vec<_> = shader
            .global_variables
            .iter()
            .filter_map(|(handle, var)| {
                let active = !info.get_entry_point(index)[handle].is_empty();
                active.then(|| var.binding.as_ref().unwrap().binding)
            })
            .collect();
        found.sort_unstable();
        assert_eq!(found, bindings.iter().map(|b| b.0).collect::<Vec<_>>());
    }
    assert_eq!(chart.kernel().abi().input_stride, 16);
    assert_eq!(chart.kernel().abi().output_stride, 16);
    assert_eq!(chart.kernel().abi().status_lane, 3);
}

#[test]
fn rejects_malformed_producer_ports_and_unsupported_consumers() {
    let source = producer(PRODUCER, 1024);
    let program = stdlib::linked("charts", "brush_fraction").unwrap();
    let rejected = |plan: &DevicePlan| {
        assert_eq!(
            HistogramChart::compile(plan, false, &program, "brush_fraction")
                .unwrap_err()
                .code,
            "E_HISTOGRAM_CHART"
        );
    };
    let mut malformed = source.clone();
    malformed.rows = (1 << 20) + 1;
    rejected(&malformed);
    malformed = source.clone();
    malformed.linked_histogram.as_mut().unwrap().shader_hash = "stale".into();
    rejected(&malformed);
    malformed = source.clone();
    malformed.resident = false;
    rejected(&malformed);
    malformed = source.clone();
    malformed.linked_program = None;
    rejected(&malformed);
    let authored_bins = format!(
        "use std::links::linked_selected; fn flat_bin(value:f64,bins:f64)->f64 {{ 0.0 }}\n{}",
        PRODUCER.replace(
            "histogram z, 65;",
            "histogram z, 65; using flat_bin, linked_selected;"
        )
    );
    rejected(&producer(&authored_bins, 1024));

    for consumer in [
        CUSTOM.replace("bin:f64,bins:f64", "bins:f64,bin:f64"),
        CUSTOM.replace("compute gpu;", ""),
        CUSTOM.replace("missing reject", "missing drop"),
        CUSTOM.replace("scatter(", "line("),
    ] {
        let program = parse(&consumer).unwrap();
        assert_eq!(
            HistogramChart::compile(&source, false, &program, "invert")
                .unwrap_err()
                .code,
            "E_HISTOGRAM_CHART"
        );
    }
}

#[test]
fn density_line_pins_the_density_producer_and_reuses_checked_projection() {
    let source = producer(PRODUCER, 1 << 20);
    let program = stdlib::linked("charts", "brush_fraction").unwrap();
    let histogram = HistogramChart::compile(&source, false, &program, "brush_fraction").unwrap();
    let direct =
        HistogramChart::compile_density_line(&source, false, &program, "brush_fraction").unwrap();
    let counted =
        HistogramChart::compile_density_line(&source, true, &program, "brush_fraction").unwrap();
    let metadata = direct.description();
    assert_eq!(metadata["port"], "density-line");
    assert_eq!(direct.bins(), 32);
    assert_eq!(metadata["storageBytes"], 1056);
    assert_eq!(metadata["densityLine"]["selectorBytes"], 4);
    assert_eq!(direct.source_bytes(), 8216);
    assert_eq!(direct.kernel().wgsl, histogram.kernel().wgsl);
    assert_ne!(direct.id(), histogram.id());
    assert_ne!(direct.id(), counted.id());
    assert_eq!(direct.transport_wgsl(), counted.transport_wgsl());
    assert!(!direct.matches_producer(&source, true));
    assert!(counted.matches_producer(&source, true));
    assert!(!direct.matches_producer(&producer(PRODUCER, 2401), false));
    let permuted = producer(
        &PRODUCER.replace("projection x,y", "projection y,x"),
        1 << 20,
    );
    assert!(!direct.matches_producer(&permuted, false));

    assert_eq!(DensityLine::Row(0).selector().unwrap(), 0);
    assert_eq!(DensityLine::Column(31).selector().unwrap(), 63);
    assert_eq!(
        DensityLine::Column(31).interval().unwrap(),
        [31.0 / 32.0, 1.0]
    );
    assert!(DensityLine::Row(32).selector().is_err());
    assert_eq!(
        serde_json::to_value(DensityLine::Column(9)).unwrap(),
        json!({"column":9})
    );

    let shader = naga::front::wgsl::parse_str(direct.transport_wgsl()).unwrap();
    let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&shader)
        .unwrap();
    for (i, entry) in shader.entry_points.iter().enumerate() {
        let active: Vec<_> = shader
            .global_variables
            .iter()
            .filter(|(handle, _)| !info.get_entry_point(i)[*handle].is_empty())
            .map(|(_, var)| var.binding.as_ref().unwrap().binding)
            .collect();
        if entry.name == HistogramChart::PACK_ENTRY {
            assert_eq!(entry.workgroup_size, [32, 1, 1]);
            assert_eq!(active, [0, 1, 5]);
        } else {
            assert_eq!(entry.name, HistogramChart::GUARD_ENTRY);
            assert_eq!(entry.workgroup_size, [1, 1, 1]);
            assert_eq!(active, [0, 2, 3, 4, 5]);
        }
    }
}
