fn main() {
    for source in [
        "iris.viz",
        "../../viz/examples/envelope.viz",
        "../../viz/examples/faceted_bands.viz",
        "../../viz/examples/percentiles.viz",
    ] {
        viz_lang_compiler::build(source).unwrap();
    }
}
