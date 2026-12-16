use serde_json::json;
use viz_lang_compiler::*;

const SOURCE: &str = "
chart cloud(x:f64,y:f64,z:f64){
    compute gpu; missing reject;
    link { projection x,y; histogram z,8; }
    scatter3d(x,y,z);
}";
const COMPATIBLE: &str = "fn equivalent(offset:f64,span:f64)->f64
    requires 0.0<=offset && offset<=span && 0.0<span
    ensures 0.0<=result && result<=1.0
    { fmin(1.0,fmax(0.0,offset/span)) }";

#[test]
fn guarded_compatible_switch_changes_data_and_device_groups_and_reparses() {
    let original = parse(SOURCE).unwrap();
    assert_eq!(parse(&render(&original)).unwrap(), original);
    assert!(render(&original).contains("using linked_bin, linked_selected;"));
    let source = format!(
        "{SOURCE}\n{COMPATIBLE}\nfn unsafe_ratio(offset:f64,span:f64)->f64 {{ offset/span }}"
    );
    let project = parse(&source).unwrap();
    let checked = verify(&project).unwrap();
    let before = visual_graph(&project, &checked.facts, "cloud").unwrap();
    let fields = editor::fields(&project, &checked.facts, "cloud").unwrap();
    let control = fields
        .iter()
        .find(|f| f.id == "links/normalization")
        .unwrap();
    assert_eq!(control.value, json!(LINKED_NORMALIZATION));
    assert!(control.choices.contains(&"equivalent".to_owned()));
    assert!(!control.choices.contains(&"unsafe_ratio".to_owned()));
    let use_helper = |name: &str| editor::FieldEdit {
        id: control.id.clone(),
        hash: control.hash.clone(),
        value: json!(name),
    };
    assert!(
        editor::edit(
            &project,
            &checked.facts,
            "cloud",
            &[use_helper("unsafe_ratio")]
        )
        .is_err()
    );

    let candidate = editor::edit(
        &project,
        &checked.facts,
        "cloud",
        &[use_helper("equivalent")],
    )
    .unwrap();
    let canonical = render(&candidate);
    assert!(canonical.contains("using linked_bin, linked_selected, equivalent;"));
    assert_eq!(parse(&canonical).unwrap(), candidate);
    let after_checked = verify(&candidate).unwrap();
    let after = visual_graph(&candidate, &after_checked.facts, "cloud").unwrap();
    assert_eq!(
        before.nodes["links/histogram"].metadata,
        after.nodes["links/histogram"].metadata
    );
    assert_eq!(
        before.nodes["links/bin"].hash,
        after.nodes["links/bin"].hash
    );
    assert_eq!(
        before.nodes["links/selection"].hash,
        after.nodes["links/selection"].hash
    );
    assert_eq!(
        before.nodes["marks/0/z"].hash,
        after.nodes["marks/0/z"].hash
    );
    let before_groups = before.dependency_groups.as_ref().unwrap();
    let after_groups = after.dependency_groups.as_ref().unwrap();
    assert_ne!(before_groups.data.key, after_groups.data.key);
    assert_ne!(
        before_groups.eligible_device.dependencies.key,
        after_groups.eligible_device.dependencies.key
    );
    assert_eq!(before_groups.layout.key, after_groups.layout.key);
    assert_eq!(
        before_groups.presentation.key,
        after_groups.presentation.key
    );
    assert_eq!(
        after.nodes["links/normalization"].metadata["id"],
        after_checked.facts["equivalent"].id
    );
    assert!(
        editor::edit(
            &candidate,
            &after_checked.facts,
            "cloud",
            &[use_helper(LINKED_NORMALIZATION)]
        )
        .is_err()
    );
    let restored_guard = editor::fields(&candidate, &after_checked.facts, "cloud")
        .unwrap()
        .into_iter()
        .find(|field| field.id == "links/normalization")
        .unwrap();
    let restored = editor::edit(
        &candidate,
        &after_checked.facts,
        "cloud",
        &[editor::FieldEdit {
            id: restored_guard.id,
            hash: restored_guard.hash,
            value: json!(LINKED_NORMALIZATION),
        }],
    )
    .unwrap();
    assert_eq!(restored, project);
    assert!(
        verify(&parse(&canonical.replace(", equivalent;", ", unsafe_ratio;")).unwrap()).is_err()
    );
}

#[test]
fn bundled_quotient_contract_rejects_bad_input_and_pins_actual_shader() {
    let name = "linked_unit_fraction";
    let module = stdlib::linked("links", name).unwrap();
    let standard = LinkedNormalization::bundled().unwrap();
    assert_eq!(
        standard.definition_id(),
        verify(&module).unwrap().facts[name].id
    );
    for (raw, expected) in [
        (vec![json!(0.0), json!(0.25)], 0.0),
        (vec![json!(1.0), json!(4.0)], 0.25),
        (vec![json!(4.0), json!(4.0)], 1.0),
    ] {
        assert_eq!(run(&module, name, raw).unwrap(), json!(expected));
    }
    for raw in [
        vec![json!(0.0), json!(0.0)],
        vec![json!(-0.1), json!(1.0)],
        vec![json!(1.01), json!(1.0)],
    ] {
        assert!(run(&module, name, raw).is_err());
    }
    let program = parse(SOURCE).unwrap();
    let report = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &report.facts, "cloud").unwrap();
    let shader = kernel.linked_program.unwrap().wgsl();
    assert!(shader.contains("return offset / span;"));
    assert!(shader.contains("positions[i].xyz - domain.low.xyz"));
    assert!(!shader.contains("/*NORMALIZATION*/"));
}
