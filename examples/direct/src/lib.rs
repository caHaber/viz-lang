#![forbid(unsafe_code)]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/volume.rs"));
}
pub use generated::{pure_volume, volume};

#[test]
fn compare_crate_with_pure_replacement() {
    for input in (-200..=200).chain([i64::MIN, i64::MAX]) {
        assert_eq!(volume(input), pure_volume(input), "input {input}");
    }
}
