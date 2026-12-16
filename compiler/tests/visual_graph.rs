use viz_lang_compiler::{ChangeKind, classify_changes, parse, verify, visual_graph};

fn graph(src: &str) -> viz_lang_compiler::VisualGraph {
    let p = parse(src).unwrap();
    let f = verify(&p).unwrap().facts;
    visual_graph(&p, &f, "c").unwrap()
}

#[test]
fn projection_and_geometry_hashes_are_local() {
    let a = graph(r#"chart c(x:f64,y:f64){missing gap;line(x,y);}"#);
    let b = graph(r#"chart c(x:f64,y:f64){missing gap;line(x,y+1.0);}"#);
    assert_eq!(a.nodes["marks/0/x"].hash, b.nodes["marks/0/x"].hash);
    assert_ne!(a.nodes["marks/0/y"].hash, b.nodes["marks/0/y"].hash);
    assert_eq!(
        a.nodes["marks/0/geometry"].hash,
        b.nodes["marks/0/geometry"].hash
    );
}

#[test]
fn title_does_not_change_projection_or_geometry() {
    let a = graph(r#"chart c(x:f64){missing gap;line(x,x);}"#);
    let b = graph(r#"chart c(x:f64){missing gap;title "new title";line(x,x);}"#);
    assert_eq!(a.nodes["marks/0/x"].hash, b.nodes["marks/0/x"].hash);
    assert_eq!(
        a.nodes["marks/0/geometry"].hash,
        b.nodes["marks/0/geometry"].hash
    );
    assert_ne!(
        a.nodes["presentation/title"].hash,
        b.nodes["presentation/title"].hash
    );
    assert_eq!(
        a.nodes["presentation/axes"].hash,
        b.nodes["presentation/axes"].hash
    );
    assert!(
        classify_changes(&a, &b)
            .iter()
            .any(|c| c.id == "presentation/title" && c.change == ChangeKind::Changed)
    );
}

#[test]
fn helper_names_are_canonicalized_in_channel_hashes() {
    let a = graph("fn helper(x:f64)->f64{x+1.0} chart c(x:f64){missing gap;line(x,helper(x));}");
    let b = graph("fn renamed(x:f64)->f64{x+1.0} chart c(x:f64){missing gap;line(x,renamed(x));}");
    assert_eq!(a.nodes["marks/0/y"].hash, b.nodes["marks/0/y"].hash);
    assert_eq!(
        a.nodes["marks/0/y"].expression.as_deref(),
        Some("helper(x)")
    );
}

#[test]
fn summarizes_and_filters_have_distinct_nodes() {
    let g = graph(
        r#"chart c(group:String,x:f64){missing drop;data rows |> group_by(group) |> summarize(avg=mean(x));line(group_index,avg) when avg>0.0;}"#,
    );
    assert!(g.nodes.contains_key("summary/partition"));
    assert!(g.nodes.contains_key("summary/reducers/avg"));
    assert!(g.nodes.contains_key("marks/0/when"));
    assert!(g.nodes.contains_key("marks/0/x"));
}
