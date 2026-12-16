use serde_json::json;
use viz_lang_compiler::*;

const SOURCE: &str = "pub chart cloud(a:f64,b:f64,c:f64) { compute gpu; missing reject; link { projection x,y; histogram z, 4; } scatter3d(a,b,c); }";

#[test]
fn cumulative_shader_and_shared_dispatch_contract() {
    use naga::valid::{Capabilities, ValidationFlags, Validator};

    let program = parse(SOURCE).unwrap();
    let report = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &report.facts, "cloud").unwrap();
    let plan = kernel.plan(&program["cloud"], &[0; 9], 0, true).unwrap();
    let histogram = plan.linked_histogram.as_ref().unwrap();
    assert_eq!(histogram.abi, LinkedProgram::HISTOGRAM_ABI);
    assert_eq!(histogram.full_entry, "histogram");
    assert_eq!(histogram.brush_entry, "histogram_selected");
    assert_eq!(
        histogram.brush_clear,
        Some([
            LinkedBinClear {
                offset: 4,
                bytes: 4
            },
            LinkedBinClear {
                offset: 32,
                bytes: 16
            },
        ])
    );
    let linked = plan.linked_program.unwrap();
    assert_eq!(histogram.shader_hash, hash(&linked.wgsl()));
    let counted = linked.compaction_recipe_with_bins(5).unwrap();
    assert_eq!(
        counted.linked_histogram.shader_hash,
        hash(&counted.counted_wgsl)
    );
    assert_ne!(counted.linked_histogram.shader_hash, histogram.shader_hash);
    assert_eq!(counted.source_grid, linked.source_grid_recipe());
    assert_eq!(
        counted.source_grid.shader_hash,
        counted.linked_histogram.shader_hash
    );
    assert_eq!(counted.source_grid.settings_bytes, 16);
    assert_eq!(counted.source_grid.cell_bytes, 4);
    assert_eq!(
        counted.linked_histogram.brush_clear.unwrap()[1],
        LinkedBinClear {
            offset: 36,
            bytes: 20
        }
    );
    let recipe = LinkedProgram::CUMULATIVE;
    assert_eq!(
        serde_json::to_value(recipe).unwrap(),
        json!({"entry":"cumulative", "shader":"linked",
               "bindings":[[4,"histogram"],[6,"cumulative"]], "dispatch":"single"})
    );
    for wgsl in [linked.wgsl(), linked.counted_wgsl()] {
        let module = naga::front::wgsl::parse_str(&wgsl).unwrap();
        let checked = Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap();
        let histogram_bindings = |entry: &str| {
            let index = module
                .entry_points
                .iter()
                .position(|p| p.name == entry)
                .unwrap();
            let mut bindings = module
                .global_variables
                .iter()
                .filter(|(handle, _)| !checked.get_entry_point(index)[*handle].is_empty())
                .filter_map(|(_, var)| var.binding.as_ref().map(|binding| binding.binding))
                .collect::<Vec<_>>();
            bindings.sort_unstable();
            bindings
        };
        assert_eq!(
            histogram_bindings(&histogram.full_entry),
            histogram_bindings(&histogram.brush_entry)
        );
        if wgsl == counted.counted_wgsl {
            assert_eq!(
                histogram_bindings(counted.source_grid.fragment_entry),
                counted
                    .source_grid
                    .bindings
                    .iter()
                    .map(|(binding, _)| *binding)
                    .collect::<Vec<_>>()
            );
            assert!(histogram_bindings(counted.source_grid.vertex_entry).is_empty());
            let grid = &counted.source_grid;
            assert_eq!(
                histogram_bindings(grid.focus_vertex),
                histogram_bindings(grid.fragment_entry)
            );
            assert_eq!(histogram_bindings(grid.focus_fragment), vec![2]);
            assert_eq!(
                (grid.focus_offset, grid.focus_vertices, grid.focus_instances),
                (8, 6, 3)
            );
        } else {
            assert!(!wgsl.contains(counted.source_grid.fragment_entry));
        }
        let index = module
            .entry_points
            .iter()
            .position(|entry| entry.name == recipe.entry)
            .unwrap();
        let entry = &module.entry_points[index];
        assert_eq!(entry.stage, naga::ShaderStage::Compute);
        assert_eq!(entry.workgroup_size, [1; 3]);
        let mut used = module
            .global_variables
            .iter()
            .filter(|(handle, _)| !checked.get_entry_point(index)[*handle].is_empty())
            .map(|(_, global)| global.binding.as_ref().unwrap().binding)
            .collect::<Vec<_>>();
        used.sort_unstable();
        assert_eq!(
            used,
            recipe.bindings.iter().map(|&(b, _)| b).collect::<Vec<_>>()
        );
    }
    assert_eq!(LinkedDistribution::default(), LinkedDistribution::Histogram);
    assert_eq!(
        serde_json::to_value(LinkedDistribution::Cumulative).unwrap(),
        json!("cumulative")
    );
    assert!(serde_json::from_value::<LinkedDistribution>(json!("cdf")).is_err());
    assert_eq!(
        LinkedDistribution::Histogram.cumulative_bytes(5).unwrap(),
        0
    );
    assert_eq!(
        LinkedDistribution::Cumulative.cumulative_bytes(5).unwrap(),
        56
    );
    assert_eq!(
        LinkedDistribution::Cumulative
            .cumulative_bytes(128)
            .unwrap(),
        1040
    );
    for bins in [0, 3, 129, u32::MAX] {
        assert!(
            LinkedDistribution::Cumulative
                .cumulative_bytes(bins)
                .is_err()
        );
    }
}

#[test]
fn equal_tail_tracks_the_checked_bin_and_rank_definitions() {
    let mut program = parse(SOURCE).unwrap();
    let emit = |p: &Program| {
        let facts = verify(p).unwrap().facts;
        gpu_kernel(p, &facts, "cloud")
            .unwrap()
            .linked_program
            .unwrap()
    };
    let linked = emit(&program);
    let recipe = linked.equal_tail_recipe().unwrap();
    assert_eq!(
        recipe.bin_definition_id,
        verify(&program).unwrap().facts["linked_bin"].id
    );
    let rank = stdlib::linked("links", "linked_decile_rank").unwrap();
    let facts = verify(&rank).unwrap().facts;
    assert_eq!(recipe.rank_definition_id, facts["linked_decile_rank"].id);
    assert_eq!(recipe.summary_bytes, 32);
    assert_eq!(recipe.pass.bindings, &[(4, "histogram"), (7, "equalTail")]);
    assert_eq!(recipe.marker_bindings, &[(2, "settings"), (8, "equalTail")]);
    for n in [1_i64, 2, 3, 9, 10, 11, 63, 65536, 1048576] {
        for d in [1_i64, 5, 9] {
            let expected = ((n * d - 1) / 10) + 1;
            assert_eq!(
                run(&rank, "linked_decile_rank", vec![json!(n), json!(d)]).unwrap(),
                json!(expected)
            );
        }
    }
    assert!(run(&rank, "linked_decile_rank", vec![json!(0), json!(1)]).is_err());
    assert!(run(&rank, "linked_decile_rank", vec![json!(100), json!(7)]).is_err());
    assert!(!linked.wgsl().contains("/*DECILE_RANK*/"));

    program.get_mut("linked_bin").unwrap().body =
        Body::Kernel(parse_expression("fmin(floor((1.0 - value) * bins), bins - 1.0)").unwrap());
    assert!(emit(&program).equal_tail_recipe().is_none());
}

#[test]
#[ignore = "requires a local z3 executable"]
fn z3_proves_the_guarded_decile_rank_interval() {
    let rank = stdlib::linked("links", "linked_decile_rank").unwrap();
    let proof = prove::prove(&rank, "linked_decile_rank").unwrap();
    assert_eq!(proof["status"], "proved");
    assert_eq!(proof["postconditions"], 2);
    assert_eq!(proof["preconditions_satisfiable"], true);
}

#[test]
fn implicit_and_explicit_links_resolve_to_checked_definitions() {
    let p = parse(SOURCE).unwrap();
    let report = verify(&p).unwrap();
    assert_eq!(p.len(), 3);
    assert_eq!(parse(&render(&p)).unwrap(), p);
    assert!(render(&p).contains("using linked_bin, linked_selected;"));
    let explicit = format!(
        "use std::links::linked_bin; use std::links::linked_selected; {}",
        render_def(&p["cloud"])
    );
    assert_eq!(parse(&explicit).unwrap(), p);
    let k = gpu_kernel(&p, &report.facts, "cloud").unwrap();
    let plan = k.plan(&p["cloud"], &[0; 9], 0, true).unwrap();
    assert_eq!(plan.transfers.readback, 0);
    assert_eq!(plan.transfers.metadata, 0);
    assert_eq!(plan.allocations, 4);
    assert!(plan.linked_program.unwrap().wgsl().contains("fn bin_index"));
    for (value, expected) in [
        (0.0, 0.0),
        (0.249, 0.0),
        (0.25, 1.0),
        (0.5, 2.0),
        (0.75, 3.0),
        (1.0, 3.0),
    ] {
        assert_eq!(
            run(&p, "linked_bin", vec![json!(value), json!(4.0)]).unwrap(),
            json!(expected)
        );
    }
    for (point, expected) in [
        ([0., 0., 0.25], true),
        ([1., 1., 0.75], true),
        ([0.5, 0.5, 1.], false),
    ] {
        let args = point
            .into_iter()
            .chain([0., 0., 1., 1., 0.25, 0.75])
            .map(|x| json!(x))
            .collect();
        assert_eq!(run(&p, "linked_selected", args).unwrap(), json!(expected));
    }
    let catalogue = stdlib::catalog().unwrap();
    for name in ["linked_bin", "linked_selected"] {
        let entry = catalogue["definitions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["name"] == name)
            .unwrap();
        assert_eq!(entry["module"], "links");
        assert_eq!(entry["fields"][0]["id"], "body");
    }
}

#[test]
fn fused_helpers_must_have_a_total_supported_body_and_matching_signature() {
    let src = render(&parse(SOURCE).unwrap());
    for body in [
        "value / bins",
        "1.0e30",
        "(value * 1.0e15) * 1.0e15",
        "sqrt(value)",
    ] {
        let mut p = parse(&src).unwrap();
        p.get_mut("linked_bin").unwrap().body = Body::Kernel(parse_expression(body).unwrap());
        assert!(verify(&p).is_err(), "{body}");
    }
    let swapped = src.replace(
        "using linked_bin, linked_selected",
        "using linked_selected, linked_bin",
    );
    assert!(verify(&parse(&swapped).unwrap()).is_err());
    assert!(parse(&format!("fn linked_bin()->bool {{ true }} {SOURCE}")).is_err());
}

#[test]
fn selection_wiring_reaches_both_linked_plots_and_only_bin_count_changes_the_distribution() {
    let graph = |source: &str| {
        let program = parse(source).unwrap();
        let checked = verify(&program).unwrap();
        visual_graph(&program, &checked.facts, "cloud").unwrap()
    };
    let original = graph(SOURCE);
    let projection = &original.nodes["links/projection"];
    assert!(projection.input_nodes.contains(&"marks/0/z".to_string()));
    for source in [
        SOURCE.replace("projection x,y", "projection y,x"),
        SOURCE.replace("histogram z", "histogram y"),
        SOURCE.replace("scatter3d(a,b,c);", "scatter3d(a,b,c) when a > 0.0;"),
    ] {
        let changed = graph(&source);
        for id in ["links/projection", "links/histogram"] {
            assert_ne!(
                original.nodes[id].hash, changed.nodes[id].hash,
                "{id}: {source}"
            );
        }
    }
    let rebinned = graph(&SOURCE.replace("z, 4", "z, 11"));
    assert_eq!(projection.hash, rebinned.nodes["links/projection"].hash);
    assert_ne!(
        original.nodes["links/histogram"].hash,
        rebinned.nodes["links/histogram"].hash
    );
}

#[test]
fn sparse_linked_marks_keep_the_dense_point_draw_contract() {
    let sparse = LinkedProgram::mark_recipe(8192);
    let dense = LinkedProgram::mark_recipe(8193);
    assert_eq!(sparse.style, "cross");
    assert_eq!(sparse.topology, "triangle-list");
    assert_eq!(sparse.draw_counts(2401), [6, 4802]);
    assert_eq!(sparse.draw_counts(0), [6, 0]);
    assert_eq!(dense.style, "point");
    assert_eq!(dense.topology, "point-list");
    assert_eq!(dense.vertex_entry, "particles");
    assert_eq!(dense.draw_counts(1_048_576), [1_048_576, 2]);
    assert_eq!(dense.draw_counts(0), [0, 2]);
    for entry in [sparse.setup_entry, dense.setup_entry] {
        assert!(
            LinkedProgram::COMPACTION_PASSES
                .iter()
                .any(|pass| pass.entry == entry && pass.shader == "setup")
        );
    }
}

#[test]
fn checked_unit_disk_reaches_the_compaction_shader_and_catalogue() {
    let library = stdlib::catalog().unwrap();
    let links: Vec<_> = library["definitions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["module"] == "links")
        .collect();
    assert_eq!(links.len(), 6);
    assert!(links.iter().any(|d| d["name"] == "linked_density_gain"));
    assert!(links.iter().any(|d| d["name"] == "linked_unit_fraction"));
    let disk = links
        .iter()
        .find(|item| item["name"] == "linked_unit_disk_q10")
        .unwrap();
    let (shader, id) = LinkedProgram::compaction_shader().unwrap();
    assert_eq!(disk["id"], id);
    assert!(shader.contains("ellipse_contains"));
    assert!(!shader.contains("/*ELLIPSE_"));
    let p = parse("use std::links::linked_unit_disk_q10;").unwrap();
    for (u, v, expected) in [
        (0, 0, true),
        (1024, 0, true),
        (-1024, 0, true),
        (0, -1024, true),
        (1024, 1024, false),
        (614, 819, true),
        (614, 820, false),
    ] {
        assert_eq!(
            run(&p, "linked_unit_disk_q10", vec![json!(u), json!(v)]).unwrap(),
            json!(expected)
        );
    }
}

#[test]
fn checked_density_gain_is_bounded_and_monotone_on_a_grid() {
    let name = "linked_density_gain";
    let p = stdlib::linked("links", name).unwrap();
    let mut previous = [0.0; 33];
    for x in 0..=32 {
        let mut left = 0.0;
        for (y, above) in previous.iter_mut().enumerate() {
            let frequency = x as f64 / 32.0;
            let share = y as f64 / 32.0;
            let gain = run(&p, name, vec![json!(frequency), json!(share)])
                .unwrap()
                .as_f64()
                .unwrap();
            assert!((0.0..=1.0).contains(&gain));
            assert!(gain >= left && gain >= *above);
            if x == 0 {
                assert_eq!(gain, 0.0);
            }
            left = gain;
            *above = gain;
        }
    }
    assert_eq!(previous[0], 0.55);
    assert_eq!(previous[32], 1.0);
}

#[test]
fn optional_density_is_a_checked_separate_reduction() {
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    let p = parse(SOURCE).unwrap();
    let kernel = gpu_kernel(&p, &verify(&p).unwrap().facts, "cloud").unwrap();
    let linked = kernel.linked_program.as_ref().unwrap();
    let counted = linked.compaction_recipe().unwrap();
    for compact in [false, true] {
        let recipe = linked.density_recipe(compact).expect("standard density");
        let source = linked.density_wgsl(compact).unwrap();
        let base = if compact {
            linked.counted_wgsl()
        } else {
            linked.wgsl()
        };
        assert_eq!(source, base.clone() + recipe.suffix);
        assert!(recipe.description().get("suffix").is_none());
        let packed = serde_json::to_string(&recipe).unwrap();
        assert!(!packed.contains("@compute"));
        assert!(packed.len() < recipe.suffix.len());
        assert!(!base.contains("density_cells"));
        assert_eq!(hash(&source), recipe.shader_hash);
        assert_eq!(recipe.bytes, 8216);
        assert_eq!(recipe.cell_brush(32, 0), None);
        assert_eq!(recipe.cell_brush(0, u32::MAX), None);
        // The floor bin and the closed brush agree on every shared
        // boundary, its two representable neighbors and both endpoints.
        for i in 0..recipe.side {
            let [x0, y0, x1, y1] = recipe.cell_brush(i, recipe.side - i - 1).unwrap();
            for j in 0..=recipe.side {
                let tie = j as f32 / recipe.side as f32;
                for v in [tie.next_down(), tie, tie.next_up()] {
                    if !(0.0..=1.0).contains(&v) {
                        continue;
                    }
                    let bin = ((v * 32.0) as u32).min(31);
                    assert_eq!((x0..=x1).contains(&v), bin == i);
                    assert_eq!((y0..=y1).contains(&v), bin == recipe.side - i - 1);
                }
            }
        }
        assert_eq!(recipe.selected_offset, recipe.all_offset + 4096);
        assert_eq!(recipe.automatic_readback_bytes, 0);
        if compact {
            assert_eq!(Some(&recipe), counted.projection_density.as_ref());
        }
        let module = naga::front::wgsl::parse_str(&source).unwrap();
        let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap();
        for (entry, expected) in [
            (recipe.full_entry, recipe.compute_bindings),
            (recipe.brush_entry, recipe.compute_bindings),
            (recipe.vertex_entry, recipe.render_bindings),
        ] {
            let i = module
                .entry_points
                .iter()
                .position(|e| e.name == entry)
                .unwrap();
            let bindings = module
                .global_variables
                .iter()
                .filter_map(|(key, var)| {
                    let binding = var.binding.as_ref()?;
                    (!info.get_entry_point(i)[key].is_empty()).then_some(binding.binding)
                })
                .collect::<Vec<_>>();
            assert_eq!(
                bindings,
                expected.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
                "{entry}"
            );
        }
    }
    for name in ["linked_bin", "linked_selected"] {
        let mut edited = p.clone();
        let replacement = if name == "linked_bin" {
            "fn changed() -> f64 {0.0}"
        } else {
            "fn changed() -> bool {true}"
        };
        edited.get_mut(name).unwrap().body = parse(replacement).unwrap()["changed"].body.clone();
        let alternate = gpu_kernel(&edited, &verify(&edited).unwrap().facts, "cloud")
            .unwrap()
            .linked_program
            .unwrap();
        assert!(alternate.density_recipe(true).is_none());
        assert!(alternate.density_recipe(false).is_none());
        assert_ne!(alternate.wgsl(), linked.wgsl());
    }
}
