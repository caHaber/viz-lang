use serde_json::json;
use viz_lang_compiler::*;

const SOURCE: &str = include_str!("../../viz/examples/flow.viz");

#[test]
fn catalogue_exposes_only_declarations_and_component_closures() {
    let p = parse(SOURCE).unwrap();
    assert_eq!(p.len(), 5);
    let catalogue = stdlib::catalog().unwrap();
    let items = catalogue["definitions"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .filter(|item| item["name"] == "wave_turn")
            .count(),
        1
    );
    assert_eq!(
        items.iter().filter(|item| item["module"] == "flow").count(),
        5
    );
    assert!(parse("use std::flow::wave_turn;").is_err());
    assert!(parse("use std::charts::linked_selected;").is_err());
    assert_eq!(stdlib::linked("flow", "gyre_u").unwrap().len(), 2);
    let original = FlowField::compile(&p, ["gyre_u", "gyre_v"]).unwrap();
    assert!(!original.wgsl().contains("gyre_u"));
    assert!(original.wgsl().contains("fn flow_step("));
    let mut changed = p.clone();
    changed.get_mut("cell_u").unwrap().body = Body::Kernel(parse_expression("x").unwrap());
    assert_eq!(
        original.id(),
        FlowField::compile(&changed, ["gyre_u", "gyre_v"])
            .unwrap()
            .id()
    );
    changed.get_mut("wave_turn").unwrap().body = Body::Kernel(parse_expression("t").unwrap());
    assert_ne!(
        original.id(),
        FlowField::compile(&changed, ["gyre_u", "gyre_v"])
            .unwrap()
            .id()
    );
    let mut identities = std::collections::BTreeSet::new();
    for pair in [
        ["gyre_u", "gyre_v"],
        ["cell_u", "cell_v"],
        ["gyre_v", "gyre_u"],
    ] {
        let field = FlowField::compile(&p, pair).unwrap();
        assert!(identities.insert(field.id().to_owned()));
        let plan = field.plan(1001, 32, [768, 384]).unwrap();
        assert_eq!(plan.workgroups, 16);
        assert_eq!(plan.state_bytes, 1001 * 32 * 16);
        assert_eq!(plan.seed_upload_bytes, 1001 * 16);
        assert_eq!(plan.step_upload_bytes, 40);
        assert_eq!(plan.settings_bytes, 32);
        assert_eq!(plan.clock_bytes, 512);
        assert_eq!(plan.clock_step_bytes, 8);
        assert_eq!(plan.batch_steps, 64);
        assert_eq!(plan.automatic_readback_bytes, 0);
        assert_eq!(plan.shader_hash, hash(&field.transport_wgsl()));
        let recipe = field.transport_recipe().unwrap();
        assert_eq!(recipe.shader_hash, plan.shader_hash);
        assert_eq!(
            recipe.advance_bindings,
            &[(0, "frame"), (1, "ring"), (2, "faults"), (4, "clock")]
        );
        assert_eq!(recipe.draw_bindings, &[(0, "frame"), (3, "ring")]);
        assert_eq!(field.plan(1_048_576, 2, [128, 64]).unwrap().batch_steps, 1);
    }
}

#[test]
fn boundary_velocity_and_guarded_shape() {
    let p = parse(SOURCE).unwrap();
    for (u, v) in [("gyre_u", "gyre_v"), ("cell_u", "cell_v")] {
        for t in [0., 1.25, 2.5, 5., 20.] {
            for f in [0., 0.125, 0.25, 0.625, 1.] {
                let sample = |name, x, y| {
                    run(&p, name, vec![json!(x), json!(y), json!(t)])
                        .unwrap()
                        .as_f64()
                        .unwrap()
                };
                for wall in [0., 1.] {
                    assert!(sample(u, wall * 2., f).abs() < 1e-12);
                    assert!(sample(v, 2. * f, wall).abs() < 1e-12);
                }
            }
        }
    }
    for name in ["wave_turn", "missing"] {
        assert!(FlowField::compile(&p, [name, "gyre_v"]).is_err());
    }
    let field = FlowField::compile(&p, ["cell_u", "cell_v"]).unwrap();
    for (n, span, size) in [
        (0, 2, [128, 64]),
        (1, 1, [128, 64]),
        (1, 257, [128, 64]),
        (1, 4, [129, 64]),
        (1_048_576, 9, [128, 64]),
        (usize::MAX, 2, [128, 64]),
    ] {
        assert!(field.plan(n, span, size).is_err());
    }
}

#[test]
fn clock_rejects_collapsed_midpoints_and_guarded_exponents() {
    for start in [-1.0, -0.125, 0., 2., 1024.] {
        FlowField::validate_step(start, 0.25).unwrap();
    }
    for (start, dt) in [
        (0., 0.),
        (0., -0.1),
        (0., 0.251),
        (0., f32::NAN),
        (0., 1e-24),
        (f32::INFINITY, 0.25),
        (f32::NAN, 0.1),
        (1e-30, 0.1),
        (16_777_216., 0.25),
        (2_097_152., 0.25),
    ] {
        assert!(
            FlowField::validate_step(start, dt).is_err(),
            "{start}, {dt}"
        );
    }
    let exact = FlowField::clock(0.3125, 0.025, 96).unwrap();
    assert!(!exact.start_rounded && exact.dt_rounded);
    for (i, &sample) in exact.steps.iter().enumerate() {
        assert_eq!(sample, [(0.3125 + i as f64 * 0.025) as f32, 0.025_f32]);
    }
    assert!(exact.steps.iter().enumerate().any(|(i, [t, _])| {
        let batch_start = exact.steps[8 * (i / 8)][0];
        batch_start + (i % 8) as f32 * 0.025_f32 != *t
    }));
    for (start, dt, steps) in [
        (0.0, 0.025, 0),
        (0.0, 0.025, 4097),
        (16_777_216., 0.025, 1),
        (1e-80, 0.025, 1),
        (0., 1e-80, 1),
    ] {
        assert!(FlowField::clock(start, dt, steps).is_err());
    }
}

#[test]
fn guarded_coordinate_edit_changes_only_integrator_and_device_groups() {
    let helper = FlowField::ADVANCE;
    let program = parse(&format!("{SOURCE}\nuse std::flow::{helper};")).unwrap();
    let report = verify(&program).unwrap();
    let names = ["gyre_u", "gyre_v"];
    let standard = FlowField::compile(&program, names).unwrap();
    let explicit = FlowField::compile_with_advance(&program, names, helper).unwrap();
    assert_eq!(standard.id(), explicit.id());
    assert_eq!(standard.advance_id(), report.facts[helper].id);
    assert_eq!(
        standard.plan(40, 4, [128, 64]).unwrap().dependency_groups,
        *standard.dependency_groups()
    );
    let field = &editor::fields(&program, &report.facts, helper).unwrap()[0];
    let edit = |value: &str| editor::FieldEdit {
        id: field.id.clone(),
        hash: field.hash.clone(),
        value: json!(value),
    };
    let slow = edit("fmin(upper, fmax(0.0, position + 0.5 * step * velocity))");
    let candidate =
        editor::edit(&program, &report.facts, helper, std::slice::from_ref(&slow)).unwrap();
    let changed = FlowField::compile_with_advance(&candidate, names, helper).unwrap();
    assert_ne!(changed.id(), standard.id());
    assert_ne!(changed.advance_id(), standard.advance_id());
    assert_ne!(
        changed.dependency_groups().integration,
        standard.dependency_groups().integration
    );
    assert_ne!(
        changed.dependency_groups().eligible_device,
        standard.dependency_groups().eligible_device
    );
    assert_eq!(
        changed.dependency_groups().velocity,
        standard.dependency_groups().velocity
    );
    assert_eq!(changed.component_ids(), standard.component_ids());
    assert_eq!(
        FlowField::compile(&candidate, names).unwrap().id(),
        standard.id()
    );

    let facts = verify(&candidate).unwrap().facts;
    assert!(editor::edit(&candidate, &facts, helper, &[slow]).is_err());
    let unsupported = editor::edit(
        &program,
        &report.facts,
        helper,
        &[edit("position / (step - step)")],
    )
    .unwrap();
    assert_eq!(
        FlowField::compile_with_advance(&unsupported, names, helper)
            .unwrap_err()
            .code,
        "E_FLOW"
    );
}

#[test]
fn checked_flow_advance_caps_both_walls_and_preserves_interior_updates() {
    let helper = FlowField::ADVANCE;
    let program = stdlib::linked("flow", helper).unwrap();
    for (inputs, expected) in [
        ([0.0, -0.5, 0.25, 2.0], 0.0),
        ([2.0, 0.5, 0.25, 2.0], 2.0),
        ([1.0, 0.5, 0.25, 1.0], 1.0),
        ([1.0, -0.5, 0.25, 2.0], 0.875),
        ([0.5, 0.0, 0.125, 1.0], 0.5),
    ] {
        assert_eq!(
            run(
                &program,
                helper,
                inputs.into_iter().map(|v| json!(v)).collect()
            )
            .unwrap(),
            json!(expected)
        );
    }
}
