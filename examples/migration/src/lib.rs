#![forbid(unsafe_code)]

#[cfg(feature = "viz-discount")]
mod pricing {
    include!(concat!(env!("OUT_DIR"), "/pricing.rs"));
}

/// Calculate the invoice total in cents. Members save 10%, rounded down
/// to whole cents. Malformed documents and negative subtotals return errors.
///
/// ```
/// let invoice = r#"{"subtotal_cents": 109}"#;
/// assert_eq!(migration::invoice_total(invoice, true), Ok(99));
/// assert_eq!(migration::invoice_total(invoice, false), Ok(109));
/// ```
pub fn invoice_total(document: &str, member: bool) -> Result<i64, String> {
    #[cfg(feature = "viz-invoice")]
    {
        pricing::invoice_total(document.to_owned(), member)
    }
    #[cfg(not(feature = "viz-invoice"))]
    {
        #[cfg(feature = "viz-discount")]
        use pricing::discount;
        #[cfg(not(feature = "viz-discount"))]
        use rust_discount as discount;

        rust_total(document, member, discount)
    }
}

// viz-lang calls this typed adapter. Cargo still owns the serde_json dependency.
fn read_subtotal(document: String) -> Result<i64, String> {
    let invoice: serde_json::Value =
        serde_json::from_str(&document).map_err(|_| "invalid JSON".to_owned())?;
    invoice
        .get("subtotal_cents")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(|| "expected integer subtotal_cents".to_owned())
}

#[cfg(any(test, not(feature = "viz-discount")))]
fn rust_discount(cents: i64, member: bool) -> i64 {
    if member { cents / 10 } else { 0 }
}

#[cfg(any(test, not(feature = "viz-invoice")))]
fn rust_total(document: &str, member: bool, discount: fn(i64, bool) -> i64) -> Result<i64, String> {
    let cents = read_subtotal(document.to_owned())?;
    if cents < 0 {
        return Err("negative subtotal".to_owned());
    }
    Ok(cents - discount(cents, member))
}

#[cfg(all(test, feature = "viz-discount"))]
#[test]
fn migration_matches_original_rust() {
    let limits = [i64::MIN, i64::MAX - 1, i64::MAX];
    for cents in (-3..=199).chain(limits) {
        let document = format!(r#"{{"subtotal_cents":{cents}}}"#);
        for member in [false, true] {
            assert_eq!(
                invoice_total(&document, member),
                rust_total(&document, member, rust_discount),
                "subtotal {cents}, member {member}"
            );
        }
    }
}
