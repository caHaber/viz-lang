use migration::invoice_total;

#[test]
fn existing_rust_callers_get_whole_cent_discounts() {
    let total: fn(&str, bool) -> Result<i64, String> = invoice_total;
    for (cents, expected) in [(0, 0), (9, 9), (10, 9), (19, 18), (20, 18), (109, 99)] {
        let document = format!(r#"{{"id":"A1","subtotal_cents":{cents}}}"#);
        assert_eq!(total(&document, true), Ok(expected));
        assert_eq!(total(&document, false), Ok(cents));
    }
}

#[test]
fn preserves_adapter_and_pricing_errors() {
    for document in ["{", r#"{"subtotal_cents": 99} trailing"#] {
        assert_eq!(invoice_total(document, true), Err("invalid JSON".into()));
    }
    for document in [
        "{}",
        "null",
        r#"{"subtotal_cents": "10"}"#,
        r#"{"subtotal_cents": 10.5}"#,
        r#"{"subtotal_cents": 9223372036854775808}"#,
    ] {
        assert_eq!(
            invoice_total(document, true),
            Err("expected integer subtotal_cents".into())
        );
    }
    assert_eq!(
        invoice_total(r#"{"subtotal_cents": -1}"#, true),
        Err("negative subtotal".into())
    );
}
