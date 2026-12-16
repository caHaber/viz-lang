use serde_json::json;
use viz_lang_compiler::{
    Body, Kind,
    editor::{FieldEdit, edit, fields},
    parse, render, stdlib, verify,
};

#[test]
fn edge_marks_are_checked_and_inspectable() {
    let p = stdlib::program().unwrap();
    let report = verify(&p).unwrap();
    for (name, kind) in [
        ("flow_map", Kind::Flow),
        ("row_flow", Kind::Sankey),
        ("dependency_matrix", Kind::Matrix),
    ] {
        let Body::Chart(plot) = &p[name].body else {
            panic!("expected a chart")
        };
        assert_eq!(plot.kind, kind);
        assert_eq!(plot.kind.channels(), ["source", "target", "weight"]);
        assert_eq!(plot.marks[0].coordinates.len(), 3);
        let single = stdlib::linked("charts", name).unwrap();
        assert_eq!(parse(&render(&single)).unwrap(), single);
        let editor = fields(&p, &report.facts, name).unwrap();
        let field = |id: &str| editor.iter().find(|f| f.id == id).unwrap();
        assert_eq!(field("backend/compute").choices, ["reference"]);
        assert!(field("marks/0/z").label.contains("weight"));
        let mark = field("presentation/kind");
        assert!(mark.choices.contains(&"matrix".to_owned()));
        let change = FieldEdit {
            id: mark.id.clone(),
            hash: mark.hash.clone(),
            value: json!(if kind == Kind::Matrix {
                "flow"
            } else {
                "matrix"
            }),
        };
        let changed = edit(&p, &report.facts, name, &[change]).unwrap();
        assert_ne!(
            verify(&changed).unwrap().facts[name].id,
            report.facts[name].id
        );
    }
}

#[test]
fn rejects_unsupported_diagram_contracts() {
    for mark in ["flow", "sankey", "matrix"] {
        let source = |opts: &str, args: &str| {
            format!("pub chart edges(s:f64,t:f64,w:f64){{missing reject;{opts}{mark}({args});}}")
        };
        let p = parse(&source("compute gpu;", "s,t,w")).unwrap();
        assert_eq!(verify(&p).unwrap_err().code, "E_DIAGRAM");
        assert_eq!(
            verify(&parse(&source("", "s,t,true")).unwrap())
                .unwrap_err()
                .code,
            "E_TYPE"
        );
        assert!(parse(&source("", "s,t")).is_err());
        assert!(parse(&source(&format!("{mark}(s,t,w);"), "s,t,w")).is_err());
    }
}
