fn main() {
    #[cfg(feature = "viz-discount")]
    viz_lang_compiler::build("pricing.viz").unwrap();
}
