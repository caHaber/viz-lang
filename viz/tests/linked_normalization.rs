use viz_runtime::linked_normalization::{NORMALIZATION_ID, normalize};

#[test]
fn generated_f32_normalization_tracks_endpoints_constant_domains_and_signed_zero() {
    let mut normalized = Vec::new();
    let min = f32::from_bits(0x2180_0000);
    let max = f32::from_bits(0x5d80_0000);
    normalize(
        &[[-0.0, -max, min], [1.0, 0.0, min], [2.0, max, min]],
        NORMALIZATION_ID,
        &mut normalized,
    )
    .unwrap();
    assert_eq!(
        normalized,
        [[0.0, 0.0, 0.5], [0.5, 0.5, 0.5], [1.0, 1.0, 0.5]]
    );
    assert_eq!(normalized[0][0].to_bits(), 0.0_f32.to_bits());
    normalize(&[[-0.0, max, -max]], NORMALIZATION_ID, &mut normalized).unwrap();
    // Float32 padding can be asymmetric across an exponent boundary.
    let padded_constants = [[0.5, 0.5000003, 0.4999997]];
    assert_eq!(normalized, padded_constants);
    assert_eq!(
        normalize(&[[min, 0.0, 0.0]], "stale", &mut normalized)
            .unwrap_err()
            .code,
        "E_STALE"
    );
    for bad in [f32::NAN, f32::INFINITY, f32::from_bits(1), f32::MAX] {
        assert_eq!(
            normalize(&[[bad, 0.0, 0.0]], NORMALIZATION_ID, &mut normalized)
                .unwrap_err()
                .code,
            "E_LINK_NORMALIZATION"
        );
    }
    assert_eq!(normalized, padded_constants);
    normalize(&[], NORMALIZATION_ID, &mut normalized).unwrap();
    assert!(normalized.is_empty());
}
