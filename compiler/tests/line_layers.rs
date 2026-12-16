use serde_json::json;
use viz_lang_compiler::editor::{FieldEdit, edit, fields};
use viz_lang_compiler::{parse, render, verify, visual_graph};

const SOURCE: &str = include_str!("../../viz/examples/faceted_bands.viz");

#[test]
fn checked_layers_round_trip_and_keep_bound_dependencies() {
    let source = format!(
        "fn bound_value(value: f64) -> f64 {{ value }}\n{}",
        SOURCE.replace("uncertainty(lower,", "uncertainty(bound_value(lower),")
    );
    let program = parse(&source).unwrap();
    let checked = verify(&program).unwrap();
    assert!(checked.facts["faceted_bands"].calls.contains("bound_value"));
    assert_eq!(parse(&render(&program)).unwrap(), program);
    let graph = visual_graph(&program, &checked.facts, "faceted_bands").unwrap();
    assert_eq!(graph.nodes["facet"].metadata["domains"], "shared");
    assert_eq!(graph.nodes["facet"].metadata["max_panels"], 4);
    assert_eq!(graph.nodes["uncertainty"].metadata["placement"], "cpu");
    let descriptors = fields(&program, &checked.facts, "faceted_bands").unwrap();
    let facet = descriptors
        .iter()
        .find(|field| field.id == "facet/column")
        .unwrap();
    assert_eq!(facet.choices, ["station"]);
    let bounds = descriptors
        .iter()
        .find(|field| field.id == "uncertainty/bounds")
        .unwrap();
    let changed = edit(
        &program,
        &checked.facts,
        "faceted_bands",
        &[
            FieldEdit {
                id: facet.id.clone(),
                hash: facet.hash.clone(),
                value: json!(null),
            },
            FieldEdit {
                id: bounds.id.clone(),
                hash: bounds.hash.clone(),
                value: json!("estimate - 1.0, estimate + 1.0"),
            },
        ],
    )
    .unwrap();
    verify(&changed).unwrap();
    let rendered = render(&changed);
    assert!(rendered.contains("uncertainty(estimate - 1.0, estimate + 1.0)"));
    assert!(!rendered.contains("facet by"));
}

#[test]
fn rejects_unsupported_grouping_and_placement() {
    for (source, code) in [
        (SOURCE.replace("by(station)", "by(sample)"), "E_FACET"),
        (SOURCE.replace("line(sample", "scatter(sample"), "E_FACET"),
        (
            SOURCE.replace("missing gap;", "missing gap;\ncompute gpu;"),
            "E_FACET",
        ),
        (
            SOURCE.replace("uncertainty(lower, upper)", "uncertainty(station, upper)"),
            "E_TYPE",
        ),
    ] {
        let error = verify(&parse(&source).unwrap()).unwrap_err();
        assert_eq!(error.code, code);
    }
}
