# Migrate one Rust function at a time

This library keeps a single Rust API through three build configurations. Members
save 10% of a nonnegative subtotal, with the discount rounded down to whole
cents. A member with a 109-cent invoice saves 10 cents.

```rust
let invoice = r#"{"subtotal_cents": 109}"#;
assert_eq!(migration::invoice_total(invoice, true), Ok(99));
assert_eq!(migration::invoice_total(invoice, false), Ok(109));
```

## Run the same consumer at each stage

Run these commands from the repository root. [The consumer tests](tests/consumer.rs)
pin the signature `fn(&str, bool) -> Result<i64, String>` and the error behavior.

| Stage | Command | What handles this request |
| --- | --- | --- |
| 1 | `cargo test --locked -p migration --no-default-features` | Rust handles the whole request. The build omits the viz-lang compiler. |
| 2 | `cargo test --locked -p migration --no-default-features --features viz-discount` | Rust calls viz-lang for the discount. |
| 3 | `cargo test --locked -p migration` | viz-lang calculates the invoice and calls Rust for JSON parsing. |

Both viz-lang configurations compile [pricing.viz](pricing.viz) in full. The
[features](Cargo.toml) select how far the Rust caller delegates. To roll back,
select the previous feature set and rebuild. Callers need no edits.

## Follow a request across the boundary

1. [build.rs](build.rs) checks the viz-lang source and generates `OUT_DIR/pricing.rs`.
   The [library](src/lib.rs) includes it in a private module. Cargo and rustc
   compile the generated code with the rest of the crate.
2. In stage 3 the public Rust wrapper converts the borrowed document to an
   owned `String`. viz-lang calls `crate::read_subtotal` through a `rust fn`
   declaration. Rust uses `serde_json` to extract an integer `subtotal_cents`.
   The Rust compiler checks the adapter signature.
3. The call requires the declared `Json` capability. The adapter remains trusted
   Rust code. viz-lang propagates parse errors with `?` and rejects a negative
   subtotal before calling `discount`, whose precondition requires nonnegative input.

The pure `price` function also runs without the host. The first command prints
`{"Ok":99}`. The second prints `{"Err":"negative subtotal"}`.

```sh
cargo run --quiet --locked -- run examples/migration/pricing.viz price '[109,true]'
cargo run --quiet --locked -- run examples/migration/pricing.viz price '[-1,false]'
```

## Check an incorrect edit

The two laws cover 400 rounding cases and 406 invoice cases. The compiler
checks them before generation and Cargo reruns them as Rust tests. A separate
test compares each migrated path against the original Rust implementation on
412 inputs, including both `i64` extremes. This gives bounded evidence. The
two implementations share a JSON adapter, so consumer tests check malformed
documents, missing fields and unsupported numeric types separately.

Preview a proposal that divides by 9. It keeps the signature and contracts
but breaks the rounding rule. This example uses a fresh database.

```sh
db="$(mktemp -d)/pricing.sqlite"
cargo run --quiet --locked -- --db "$db" init examples/migration/pricing.viz
cargo run --quiet --locked -- --db "$db" show discount
cargo run --quiet --locked -- --db "$db" preview - <<'PATCH'
{
  "base": 1,
  "put": "pub fn discount(cents: i64, member: bool) -> i64 requires cents >= 0 ensures result >= 0 ensures result <= cents { if member { cents / 9 } else { 0 } }"
}
PATCH
```

The preview intentionally exits with `E_LAW` for `round_discount_down` on
`cents = 9, member = true`. The proposal would grant one cent too early.
Revision 1 stays checked and [pricing.viz](pricing.viz) stays unchanged. Cargo
builds from that file, so export any accepted database edits before rebuilding.
