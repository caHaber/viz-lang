use serde_json::Value;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    process::{Command, Output},
};
use viz_runtime::input::StreamDecoder;

const IRIS_SOURCE: &str = r#"
pub chart iris_stream(sepal: f64, petal: f64, petal_width: f64) {
    compute gpu;
    missing reject;
    axes "Sepal length (cm)", "Petal length (cm)", "Petal width (cm)";
    link {
        projection x, y;
        histogram z, 73;
    }
    rows |> scatter3d(sepal, petal, petal_width);
}
"#;

fn viz(source: &Path, data: &Path, name: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_viz"))
        .arg("stream-review")
        .arg(source)
        .arg(name)
        .arg(data)
        .args(args)
        .output()
        .unwrap()
}

fn json(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn reject(output: Output, message: &str) {
    assert!(!output.status.success());
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostic.contains(message), "{diagnostic}");
}

#[test]
fn rejects_invalid_counts_boxes_paths_and_nonlinked_chart_before_gpu() {
    let source = Path::new("viz/examples/stream-lab.viz");
    let data = Path::new("arrow/fixtures/normalized.arrows");
    let png = data.to_str().unwrap();
    let original = fs::read(data).unwrap();
    reject(viz(source, data, "streamed_ridge", &["0"]), "ROWS must");
    reject(
        viz(source, data, "streamed_ridge", &["1048577"]),
        "ROWS must",
    );
    reject(
        viz(
            source,
            data,
            "streamed_ridge",
            &["2401", "--box", "NaN", "0", "0", "1", "1", "1"],
        ),
        "finite f32",
    );
    reject(
        viz(
            source,
            data,
            "streamed_ridge",
            &["2401", "--box", "2", "0", "0", "1", "1", "1"],
        ),
        "box minima",
    );
    reject(
        viz(source, data, "streamed_ridge", &["2401", "--png", png]),
        "new path",
    );
    assert_eq!(fs::read(data).unwrap(), original);
    reject(viz(source, data, "ridge_reference", &["2401"]), "chart");
}

fn cpu_reference(iris: &[u8]) -> ([[f32; 3]; 2], [u32; 73], [u32; 73]) {
    let mut decoder = StreamDecoder::new(4096, 4096);
    let mut input = iris;
    let mut points = Vec::new();
    for weight in [7813, 7812] {
        let (used, batch) = decoder.push(input).unwrap();
        input = &input[used..];
        let batch = batch.unwrap();
        let columns = ["sepal", "petal", "petal_width"]
            .map(|name| batch.columns.iter().find(|c| c.name == name).unwrap());
        for row in 0..batch.rows {
            let point = columns.map(|c| {
                assert!(c.is_valid(row));
                f64::from_le_bytes(c.values[row * 8..row * 8 + 8].try_into().unwrap()) as f32
            });
            points.push((point, weight));
        }
    }
    let lows: [f32; 3] = std::array::from_fn(|axis| {
        points
            .iter()
            .map(|(p, _)| p[axis])
            .fold(f32::INFINITY, f32::min)
    });
    let highs: [f32; 3] = std::array::from_fn(|axis| {
        points
            .iter()
            .map(|(p, _)| p[axis])
            .fold(f32::NEG_INFINITY, f32::max)
    });
    let mut all = [0; 73];
    let mut brushed = [0; 73];
    for (p, weight) in points {
        let x = (p[0] - lows[0]) / (highs[0] - lows[0]);
        let z = (p[2] - lows[2]) / (highs[2] - lows[2]);
        let bin = ((z * 73.0) as usize).min(72);
        all[bin] += weight;
        if x <= 0.45 {
            brushed[bin] += weight;
        }
    }
    ([lows, highs], all, brushed)
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn reviews_native_gpu_stream_and_indirect_reuse_at_one_million_rows() {
    let directory = Path::new("target").join(format!("stream-review-test-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let source = directory.join("iris.viz");
    let data = directory.join("iris-million.arrows");
    let export = directory.join("iris.png");
    fs::write(&source, IRIS_SOURCE).unwrap();

    // Replay two genuine 64-row messages from the checked-in Iris stream.
    let iris = include_bytes!("../arrow/fixtures/iris.arrows");
    let schema_end = 8 + u32::from_le_bytes(iris[4..8].try_into().unwrap()) as usize;
    let mut probe = StreamDecoder::new(4096, 4096);
    let (first_end, first) = probe.push(iris).unwrap();
    assert_eq!(first.unwrap().rows, 64);
    let (second_size, second) = probe.push(&iris[first_end..]).unwrap();
    assert_eq!(second.unwrap().rows, 64);
    let records = [
        &iris[schema_end..first_end],
        &iris[first_end..first_end + second_size],
    ];
    {
        let mut file = File::create(&data).unwrap();
        file.write_all(&iris[..schema_end]).unwrap();
        for i in 0..15625 {
            file.write_all(records[i % 2]).unwrap();
        }
        file.write_all(&iris[iris.len() - 8..]).unwrap();
    }

    let report = json(viz(
        &source,
        &data,
        "iris_stream",
        &["1000000", "--inspect", "--png", export.to_str().unwrap()],
    ));
    fs::write(
        directory.join("review.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    eprintln!("native report: {}", directory.join("review.json").display());
    assert_eq!(report["workload"]["rows"], 1_000_000);
    assert_eq!(report["workload"]["record_batches"], 15625);
    assert_eq!(
        report["workload"]["ipc_sha256"],
        "5d94601f8a642a6935bc0857a1fa5b65545e3e7b9c83a8fb2005a619f8a8e1b9"
    );
    assert_eq!(
        report["transfers"]["ipc_input_bytes"],
        fs::metadata(&data).unwrap().len()
    );
    assert_eq!(
        report["transfers"]["initial"]["packed_input_bytes"],
        12_000_000
    );
    assert_eq!(report["transfers"]["initial"]["first_upload_bytes"], 768);
    assert_eq!(
        report["transfers"]["initial"]["first_upload_ipc_consumed_bytes"],
        first_end
    );
    assert!(
        report["transfers"]["initial"]["first_upload_ipc_intake_bytes"]
            .as_u64()
            .unwrap()
            >= first_end as u64
    );

    assert_eq!(report["transfers"]["reuse"]["packed_input_bytes"], 0);
    assert_eq!(report["transfers"]["automatic_readback_bytes"], 0);
    assert_eq!(report["transfers"]["explicit_inspection_bytes"], 636);
    assert_eq!(report["transfers"]["explicit_export_bytes"], 256 * 192 * 4);
    assert_eq!(report["inspection"]["compacted_rows"], 1_000_000);
    assert_eq!(report["inspection"]["projection_errors"], 0);
    assert_eq!(report["inspection"]["histogram"]["total"], 1_000_000);
    assert!(
        report["inspection"]["histogram"]["selected"]
            .as_u64()
            .unwrap()
            < 1_000_000
    );
    let (bounds, all, brushed) = cpu_reference(iris);
    assert_eq!(
        report["inspection"]["bounds"]["min"],
        serde_json::json!(bounds[0])
    );
    assert_eq!(
        report["inspection"]["bounds"]["max"],
        serde_json::json!(bounds[1])
    );
    assert_eq!(
        report["inspection"]["histogram"]["all_bins"],
        serde_json::json!(all.as_slice())
    );
    assert_eq!(
        report["inspection"]["histogram"]["brushed_bins"],
        serde_json::json!(brushed.as_slice())
    );
    assert_eq!(
        report["inspection"]["histogram"]["selected"],
        brushed.iter().sum::<u32>()
    );
    let resources = report["memory"]["resident_graph_resources"]
        .as_object()
        .unwrap();
    assert_eq!(
        resources.values().map(|v| v.as_u64().unwrap()).sum::<u64>(),
        report["memory"]["peak_resident_bytes"].as_u64().unwrap()
    );
    assert!(
        report["timings_ms"]["reselect_and_draw_queue_complete"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    assert_eq!(&fs::read(export).unwrap()[..8], b"\x89PNG\r\n\x1a\n");
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn rejects_incomplete_streams_and_accounts_for_empty_selection_and_projection_guard() {
    let source = Path::new("viz/examples/stream-lab.viz");
    let data = Path::new("arrow/fixtures/normalized.arrows");
    reject(
        viz(source, data, "streamed_ridge", &["2400"]),
        "exceeds declared",
    );
    reject(
        viz(source, data, "streamed_ridge", &["2402"]),
        "expected 2402",
    );
    let report = json(viz(
        source,
        data,
        "streamed_ridge",
        &[
            "2401",
            "--box",
            "999",
            "999",
            "999",
            "999",
            "999",
            "999",
            "--inspect",
        ],
    ));
    assert_eq!(report["inspection"]["compacted_rows"], 0);
    assert_eq!(report["inspection"]["histogram"]["total"], 0);
    assert!(report["inspection"]["bounds"].is_null());
    assert_eq!(
        report["inspection"]["readback_bytes"]["bounds_with_count"],
        4
    );
    assert_eq!(report["transfers"]["explicit_inspection_bytes"], 252);
    let report = json(viz(source, data, "streamed_ridge", &["2401"]));
    assert_eq!(report["projection_guard_status"], "uninspected");
    assert_eq!(report["transfers"]["explicit_inspection_bytes"], 0);
    assert_eq!(report["transfers"]["explicit_export_bytes"], 0);
    let directory =
        Path::new("target").join(format!("stream-review-guards-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let truncated = directory.join("truncated.arrows");
    let bytes = fs::read(data).unwrap();
    fs::write(&truncated, &bytes[..bytes.len() - 8]).unwrap();
    reject(
        viz(source, &truncated, "streamed_ridge", &["2401"]),
        "end marker",
    );

    let guarded = directory.join("guarded.viz");
    let chart = fs::read_to_string(source)
        .unwrap()
        .replace("z / 100.0", "sqrt(z - 80.0)");
    fs::write(&guarded, chart).unwrap();
    let report = json(viz(
        &guarded,
        data,
        "streamed_ridge",
        &["2401", "--inspect"],
    ));
    assert_eq!(report["inspection"]["projection_errors"], 2159);
    assert_eq!(report["inspection"]["compacted_rows"], 242);
    assert_eq!(report["inspection"]["projection_guard"], "failed");
    assert_eq!(report["inspection"]["linked_data_available"], false);
    assert_eq!(report["inspection"]["histogram"]["total"], 0);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn sealed_stream_projection_rejects_foreign_runtime_and_incomplete_input() {
    use viz_gpu::Runtime;
    use viz_lang_compiler::{gpu_kernel, parse, verify};

    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let other = pollster::block_on(Runtime::new()).unwrap();
    let program = parse(IRIS_SOURCE).unwrap();
    let checked = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &checked.facts, "iris_stream").unwrap();
    let plan = kernel.plan_linked_rows(&program["iris_stream"], 2).unwrap();
    let mut foreign = other.allocate_stream_input(2, 3).unwrap();
    assert!(runtime.write_stream_input(&mut foreign, &[0; 6]).is_err());
    other.write_stream_input(&mut foreign, &[0; 6]).unwrap();
    other.flush_stream_input().unwrap();
    assert!(
        runtime
            .dispatch_stream_linked_projection(&kernel, &plan, foreign)
            .is_err()
    );

    let incomplete = runtime.allocate_stream_input(2, 3).unwrap();
    assert!(
        runtime
            .dispatch_stream_linked_projection(&kernel, &plan, incomplete)
            .is_err()
    );

    let mut wrong_stride = runtime.allocate_stream_input(2, 2).unwrap();
    runtime
        .write_stream_input(&mut wrong_stride, &[0; 4])
        .unwrap();
    runtime.flush_stream_input().unwrap();
    assert!(
        runtime
            .dispatch_stream_linked_projection(&kernel, &plan, wrong_stride)
            .is_err()
    );
}

#[test]
fn rejects_duplicate_distribution_flag_before_opening_the_device() {
    for option in ["--cumulative", "--equal-tail"] {
        reject(
            viz(
                Path::new("viz/examples/stream-lab.viz"),
                Path::new("arrow/fixtures/normalized.arrows"),
                "streamed_ridge",
                &["2401", option, option],
            ),
            "expected unique",
        );
    }
}

#[test]
#[ignore = "requires a WebGPU adapter"]
fn cumulative_stream_receipt_accounts_for_prefix_storage_and_optional_inspection() {
    let source = Path::new("viz/examples/stream-lab.viz");
    let data = Path::new("arrow/fixtures/normalized.arrows");
    let mut args = vec![
        "2401",
        "--box",
        "-3",
        "-3",
        "0.35",
        "3",
        "3",
        "0.8",
        "--ellipse",
        "--cumulative",
        "--equal-tail",
    ];
    let uninspected = json(viz(source, data, "streamed_ridge", &args));
    assert_eq!(uninspected["workload"]["distribution"], "cumulative");
    assert_eq!(uninspected["transfers"]["automatic_readback_bytes"], 0);
    assert_eq!(uninspected["transfers"]["explicit_inspection_bytes"], 0);
    assert!(uninspected["inspection"].is_null());
    let resources = &uninspected["memory"]["resident_graph_resources"];
    assert_eq!(resources["cumulative"], 240);
    assert_eq!(resources["equal_tail"], 32);
    assert_eq!(uninspected["workload"]["equal_tail"]["summaryBytes"], 32);
    assert_eq!(resources["histogram"], 240);
    assert_eq!(
        resources
            .as_object()
            .unwrap()
            .values()
            .map(|v| v.as_u64().unwrap())
            .sum::<u64>(),
        uninspected["memory"]["resident_graph_bytes"]
    );
    assert_eq!(
        uninspected["passes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|step| step["pass"] == "prefix linked histogram")
            .count(),
        2
    );
    args.push("--inspect");
    let inspected = json(viz(source, data, "streamed_ridge", &args));
    let stats = &inspected["inspection"];
    assert_eq!(inspected["transfers"]["automatic_readback_bytes"], 0);
    assert_eq!(inspected["transfers"]["explicit_inspection_bytes"], 548);
    assert_eq!(stats["readback_bytes"]["cumulative"], 240);
    assert_eq!(stats["readback_bytes"]["equal_tail"], 32);
    assert_eq!(
        stats["equal_tail"]["all"]["count"],
        stats["histogram"]["total"]
    );
    assert_eq!(
        stats["equal_tail"]["selected"]["count"],
        stats["histogram"]["selected"]
    );
    assert_eq!(
        stats["cumulative"]["denominator"],
        stats["histogram"]["total"]
    );
    assert!(stats["histogram"]["selected"].as_u64().unwrap() > 0);
    for (counts, through) in [
        ("all_bins", "all_through_bin"),
        ("brushed_bins", "brushed_through_bin"),
    ] {
        let mut sum = 0u64;
        let expected = stats["histogram"][counts]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                sum += v.as_u64().unwrap();
                sum
            })
            .collect::<Vec<_>>();
        assert_eq!(stats["cumulative"][through], serde_json::json!(expected));
    }
    for (population, counts) in [("all", "all_bins"), ("selected", "brushed_bins")] {
        let bins = stats["histogram"][counts].as_array().unwrap();
        let sorted: Vec<_> = bins
            .iter()
            .enumerate()
            .flat_map(|(bin, count)| std::iter::repeat_n(bin, count.as_u64().unwrap() as usize))
            .collect();
        for (field, numer) in [("p10", 1), ("p50", 5), ("p90", 9)] {
            let bin = (sorted.len() * numer)
                .div_ceil(10)
                .checked_sub(1)
                .map(|rank| sorted[rank]);
            assert_eq!(
                stats["equal_tail"][population][field],
                serde_json::json!(bin)
            );
        }
    }
}

#[test]
fn source_grid_options_reject_invalid_dimensions_ordinals_and_outputs_before_gpu() {
    let source = Path::new("viz/examples/stream-lab.viz");
    let data = Path::new("arrow/fixtures/normalized.arrows");
    let existing = data.to_str().unwrap();
    let cases = [
        (vec!["2401", "--source-grid", "0"], "positive integer"),
        (vec!["2401", "--source-grid", "48"], "exactly divide"),
        (
            vec!["2401", "--grid-png", existing],
            "require --source-grid",
        ),
        (vec!["2401", "--source-row", "0"], "require --source-grid"),
        (vec!["2401", "--focus-row", "101"], "requires --source-grid"),
        (
            vec!["2401", "--source-grid", "49", "--focus-row", "-1"],
            "zero-based integer",
        ),
        (
            vec!["2401", "--source-grid", "49", "--focus-row", "1.5"],
            "zero-based integer",
        ),
        (
            vec!["2401", "--source-grid", "49", "--focus-row", "2401"],
            "less than ROWS",
        ),
        (
            vec![
                "2401",
                "--source-grid",
                "49",
                "--focus-row",
                "101",
                "--focus-row",
                "102",
            ],
            "expected unique",
        ),
        (
            vec!["2401", "--source-grid", "49", "--source-row", "2401"],
            "less than ROWS",
        ),
        (
            vec!["2401", "--source-grid", "49", "--grid-png", existing],
            "new path",
        ),
        (
            vec![
                "2401",
                "--source-grid",
                "49",
                "--png",
                "target/new-grid-png",
                "--grid-png",
                "./target/new-grid-png",
            ],
            "distinct output paths",
        ),
        (
            vec!["2401", "--source-grid", "49", "--source-grid", "7"],
            "expected unique",
        ),
    ];
    for (args, diagnostic) in cases {
        reject(viz(source, data, "streamed_ridge", &args), diagnostic);
    }
}

#[test]
#[ignore = "requires a WebGPU adapter"]
fn focused_source_row_changes_all_linked_panels_and_leaves_the_grid_unchanged() {
    let source = Path::new("viz/examples/stream-lab.viz");
    let data = Path::new("arrow/fixtures/normalized.arrows");
    let directory = Path::new("target").join(format!("stream-focus-test-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let decode = |path: &Path| {
        let decoder = png::Decoder::new(std::io::BufReader::new(File::open(path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!(
            (info.width, info.height, info.color_type),
            (256, 192, png::ColorType::Rgba)
        );
        pixels.truncate(info.buffer_size());
        pixels
    };
    for (minimum, retained) in [("0.35", true), ("0.60", false)] {
        let mut frames = Vec::new();
        let mut grids = Vec::new();
        let mut graph_sizes = Vec::new();
        for focus in [false, true] {
            let frame = directory.join(format!("linked-{minimum}-{focus}.png"));
            let grid = directory.join(format!("grid-{minimum}-{focus}.png"));
            let mut args = vec![
                "2401",
                "--source-grid",
                "49",
                "--box",
                "-3",
                "-3",
                minimum,
                "3",
                "3",
                "1.10",
                "--png",
                frame.to_str().unwrap(),
                "--grid-png",
                grid.to_str().unwrap(),
            ];
            if focus {
                args.extend(["--focus-row", "101"]);
            }
            // Exercise combining the two controls independently on the
            // excluded case. The retained focus never maps the inverse index.
            let inspect = focus && !retained;
            if inspect {
                args.extend(["--source-row", "101"]);
            }
            let report = json(viz(source, data, "streamed_ridge", &args));
            assert_eq!(report["transfers"]["automatic_readback_bytes"], 0);
            assert_eq!(
                report["transfers"]["explicit_export_bytes"],
                (256 * 192 + 49 * 49) * 4
            );
            assert_eq!(
                report["transfers"]["explicit_inspection_bytes"],
                if inspect { 4 } else { 0 }
            );
            if inspect {
                assert_eq!(report["source_row_inspection"]["ordinal"], 101);
                assert!(report["source_row_inspection"]["retained_slot"].is_null());
            } else {
                assert!(report["source_row_inspection"].is_null());
            }
            if focus {
                assert_eq!(
                    report["source_focus"],
                    serde_json::json!({
                        "ordinal":101,"settings_buffer_offset":8,"settings_upload_bytes":4,
                        "new_resident_bytes":0,"readback_bytes":0,"draw_submissions":1,
                        "source_grid_redraws":0,"histogram_dispatches":0,"marker_vertices":6,"marker_instances":3,
                    })
                );
                assert_eq!(
                    report["transfers"]["reuse"]["source_focus_settings_bytes"],
                    4
                );
                assert!(
                    report["timings_ms"]["source_focus_and_draw_queue_complete"]
                        .as_f64()
                        .unwrap()
                        > 0.0
                );
                let focus_passes: Vec<_> = report["passes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|pass| pass["phase"] == "source focus")
                    .collect();
                assert_eq!(focus_passes.len(), 2);
                assert_eq!(focus_passes[0]["pass"], "upload source focus ordinal");
                assert_eq!(
                    focus_passes[1]["pass"],
                    "redraw linked panels with source focus"
                );
            } else {
                assert!(report.get("source_focus").is_none());
            }
            graph_sizes.push(report["memory"]["resident_graph_bytes"].as_u64().unwrap());
            frames.push(decode(&frame));
            grids.push(fs::read(&grid).unwrap());
        }
        assert_eq!(graph_sizes[0], graph_sizes[1]);
        assert_eq!(grids[0], grids[1]);
        let layout = viz_lang_compiler::link_layout(256.0, 192.0).unwrap();
        for [x, y, w, h] in [layout.main, layout.projection, layout.histogram] {
            let change = (y as usize..(y + h) as usize).any(|row| {
                (x as usize..(x + w) as usize).any(|col| {
                    let offset = 4 * (row * 256 + col);
                    frames[0][offset..offset + 4] != frames[1][offset..offset + 4]
                })
            });
            assert_eq!(
                change, retained,
                "panel origin [{x}, {y}] at minimum {minimum}"
            );
        }
        if !retained {
            assert_eq!(frames[0], frames[1]);
        }
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
#[ignore = "requires a WebGPU adapter"]
fn source_grid_residency_exact_lookup_and_padded_png_accounting() {
    let source = Path::new("viz/examples/stream-lab.viz");
    let data = Path::new("arrow/fixtures/normalized.arrows");
    let directory = Path::new("target").join(format!("stream-grid-test-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let path = directory.join("grid.png");
    let without = json(viz(source, data, "streamed_ridge", &["2401"]));
    let resident = json(viz(
        source,
        data,
        "streamed_ridge",
        &["2401", "--source-grid", "49"],
    ));
    assert!(without["workload"]["source_grid"].is_null());
    assert_eq!(
        resident["workload"]["source_grid"]["size"],
        serde_json::json!([49, 49])
    );
    assert_eq!(resident["transfers"]["automatic_readback_bytes"], 0);
    assert_eq!(resident["transfers"]["explicit_inspection_bytes"], 0);
    assert_eq!(resident["transfers"]["explicit_export_bytes"], 0);
    assert_eq!(
        resident["transfers"]["initial"]["source_grid_settings_bytes"],
        16
    );
    let resources = &resident["memory"]["resident_graph_resources"];
    assert_eq!(resources["source_index"], 2401 * 8);
    assert_eq!(resources["source_grid_settings"], 16);
    assert_eq!(resources["source_grid_color_texture"], 2401 * 4);
    assert_eq!(
        resources
            .as_object()
            .unwrap()
            .values()
            .map(|item| item.as_u64().unwrap())
            .sum::<u64>(),
        resident["memory"]["resident_graph_bytes"].as_u64().unwrap()
    );
    let grid_passes = resident["passes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|stage| stage["pass"] == "draw linked source grid")
        .map(|stage| stage["phase"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(grid_passes, ["initial and reselect", "brush"]);

    let observed = json(viz(
        source,
        data,
        "streamed_ridge",
        &[
            "2401",
            "--source-grid",
            "49",
            "--source-row",
            "101",
            "--grid-png",
            path.to_str().unwrap(),
        ],
    ));
    assert_eq!(observed["source_row_inspection"]["ordinal"], 101);
    assert_eq!(observed["source_row_inspection"]["retained_slot"], 101);
    assert_eq!(observed["transfers"]["explicit_inspection_bytes"], 4);
    assert_eq!(observed["transfers"]["explicit_export_bytes"], 2401 * 4);
    assert_eq!(observed["source_grid_export"]["staging_bytes_per_row"], 256);
    assert_eq!(observed["source_grid_export"]["staging_bytes"], 49 * 256);
    let bytes = fs::read(&path).unwrap();
    assert_eq!(observed["source_grid_export"]["file_bytes"], bytes.len());
    assert_eq!(&bytes[16..24], &[0, 0, 0, 49, 0, 0, 0, 49]);
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    // The source fixture orders a 49 × 49 grid by y, then x. Its x
    // coordinates span -3..=3 with step 0.125. The brush admits x <= -0.3,
    // equivalent to the first 22 columns after normalization.
    let brushed = &pixels[..4];
    let retained = &pixels[48 * 4..49 * 4];
    assert_ne!(brushed, retained);
    for (ordinal, pixel) in pixels[..info.buffer_size()]
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
    {
        assert_eq!(
            pixel,
            if ordinal % 49 < 22 { brushed } else { retained },
            "source ordinal {ordinal}"
        );
    }

    let excluded = json(viz(
        source,
        data,
        "streamed_ridge",
        &[
            "2401",
            "--source-grid",
            "49",
            "--source-row",
            "101",
            "--box",
            "999",
            "999",
            "999",
            "999",
            "999",
            "999",
        ],
    ));
    assert_eq!(excluded["source_row_inspection"]["ordinal"], 101);
    assert!(excluded["source_row_inspection"]["retained_slot"].is_null());
    assert_eq!(excluded["transfers"]["explicit_inspection_bytes"], 4);
    assert_eq!(excluded["transfers"]["automatic_readback_bytes"], 0);
    fs::remove_dir_all(directory).unwrap();
}
