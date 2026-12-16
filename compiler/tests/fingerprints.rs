use viz_lang_compiler::{CHECKER, hash};

#[test]
fn build_fingerprints_match_the_sources_in_this_checkout() {
    assert_eq!(CHECKER.len(), 64);
    assert!(CHECKER.bytes().all(|v| v.is_ascii_hexdigit()));
    assert_eq!(
        env!("VIZ_LANG_WEBGPU_ABI"),
        hash(&include_str!("../src/webgpu.rs"))
    );
    assert_eq!(
        env!("VIZ_LANG_PROOF_MODEL"),
        hash(&include_str!("../src/prove.rs"))
    );
}
