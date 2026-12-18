# viz-lang language reference

The [site reference](https://cahaber.github.io/viz-lang/reference.html) lists every construct, chart clause, library definition and command, checked against the compiler; the [Learn page](https://cahaber.github.io/viz-lang/learn.html) introduces the language in order. This page explains the design in more depth.

A `.viz` file defines a set of named functions, specification helpers, Rust imports, executable laws, kernels and [charts](visualization.md). Names must be unique across declarations. Declaration order is immaterial. Calls, including calls in contracts, must form an acyclic graph.

## A complete program

Save this as `split.viz`. The public entry point accepts any signed integer. It reports a negative amount as data, while the internal helper expects a nonnegative argument.

```viz
fn amount(cents: i64) -> Result<i64, String> {
    if cents < 0 { Err("negative amount") } else { Ok(cents) }
}

fn half(cents: i64) -> i64
    requires cents >= 0
    ensures result >= 0
    ensures result <= cents
{
    cents / 2
}

pub fn share(cents: i64) -> Result<i64, String>
    ensures cents >= 0 || result == Err("negative amount")
{
    let valid = amount(cents)?;
    Ok(half(valid))
}

law round_down(cents: i64 in 0..=100) {
    let paid = half(cents);
    paid * 2 <= cents && cents < (paid + 1) * 2
}

law reject_negative() { share(-1) == Err("negative amount") }
```

Run these commands from the repository root with the file there.

```sh
cargo run --quiet --locked -- check split.viz
cargo run --quiet --locked -- run split.viz share '[17]'
cargo run --quiet --locked -- run split.viz share '[-1]'
```

The check covers 102 law cases. The two calls print `{"Ok":8}` and `{"Err":"negative amount"}`. Both calls succeed as CLI operations. Calling `half` directly with `[-1]` instead fails with `E_REQUIRES`.

## Declarations

In this grammar, quotes mark source tokens, `[ … ]` means optional and `{ … }` means repetition. Lists allow a trailing comma.

```text
function  = ["pub"] "fn" name "(" params ")" "->" type [needs] {clause} block
helper    = "spec" "fn" name "(" params ")" "->" type {clause} block
import    = "rust" "fn" name "(" params ")" "->" type needs "=" path ";"
law       = "law" name "(" domains ")" block
params    = [param {"," param} [","]]
param     = name ":" type
domains   = [domain {"," domain} [","]]
domain    = name ":" ("bool" | "i64" "in" integer "..=" integer)
type      = "i64" | "f64" | "bool" | "String" | "Result" "<" type "," type ">"
needs     = "needs" "[" [name {"," name} [","]] "]"
clause    = ("requires" | "ensures") expression
block     = "{" {"let" name "=" expression ";"} expression "}"
```

- Use plain ASCII Rust identifiers. viz-lang additionally reserves the numeric built-ins, `chart`, `when`, `rust`, `spec`, `law`, `needs`, `requires`, `ensures`, `result`, `Ok`, `Err` and `gen`. Raw identifiers and `_` alone are invalid.
- Use `//` or `/* … */` comments. Documentation comments and attributes are unsupported. Formatting and exporting regenerate source in name order and discard comments.
- `pub` exposes a function in the generated Rust module. The CLI can also interpret private functions. Helpers, imports and laws are private.
- A function without `needs` is pure. An empty `needs []` on a viz-lang function is equivalent to omitting it. A Rust import requires at least one capability.

## Expressions and values

Every block ends in a value without a semicolon. Local `let` bindings are immutable, infer their type from the initializer and cannot shadow an active variable. Calls use `name(arg, …)` and evaluate arguments left to right. Use `if condition { value } else { other }` or an `else if` chain ending in `else`. The condition must be a boolean and both branches must have the same type. Only the selected branch runs.

| Binding strength, highest first | Operators | Types and behavior |
| --- | --- | --- |
| Postfix | `?` | Unwrap a successful `Result` or return its error |
| Prefix | `-`, `!` | Negate a number or invert a boolean |
| Multiplication | `*`, `/`, `%` | Two numbers of the same type |
| Addition | `+`, `-` | Two numbers of the same type |
| Comparison | `==`, `!=`, `<`, `<=`, `>`, `>=` | Equality compares values of the same type. Ordering requires numbers of the same type. |
| Conjunction | `&&` | Evaluate the right operand only if the left is true |
| Disjunction | `\|\|` | Evaluate the right operand only if the left is false |
| Pipeline | `\|>` | Supply the expression on the left as the first argument of the next call |

Binary operators group leftward. Use parentheses for nested comparisons. Write `0 <= x && x < 10` for a range test.

- **Integers** are signed 64-bit values. Decimal, binary, octal and hexadecimal literals accept underscores and an optional `i64` suffix. Division truncates toward zero. Overflow, zero divisors and both `i64::MIN / -1` and `i64::MIN % -1` trap in debug and release builds. Write the minimum literal as `-9223372036854775808`.
- **Booleans** are `true` and `false`. There are no implicit conversions between booleans and integers.
- **Strings** use Rust-style quoted or raw string literals. All values can be read repeatedly. Generated Rust may clone owned values such as strings.
- **Results** use `Ok(value)` and `Err(error)`. The checker needs an expected `Result<T, E>` from a return position, a typed call argument or the right side of an equality comparison with a known left type. Write `share(3) == Ok(1)`. A standalone `let x = Ok(1);` lacks the error type and fails with `E_INFER`.
- **Propagation** with `?` requires an operand of type `Result<T, E>` inside a function returning `Result<U, E>`. The error types must match exactly. An `Err` skips the rest of the body and still passes through the function’s postconditions.

### Experimental pipelines

A scalar pipe applies a named function from left to right. The destination needs parentheses, even when the piped value is its only argument. For example, `x + 1.0 |> fabs() |> fmin(10.0)` means `fmin(fabs(x + 1.0), 10.0)`. The result of a stage can propagate an error using `?`.

```viz
fn limit(x: f64) -> f64 {
    x |> fabs() |> fmin(10.0)
}

pub chart depth(t: i64, x: f64, active: bool) {
    missing gap;
    rows |> filter(active)
         |> mutate(depth = x * 2.0)
         |> mutate(height = depth |> limit())
         |> line(to_float(t), height) as "Depth";
    rows |> line(to_float(t), x) as "Raw";
}
```

Each `rows` pipeline describes one series. An optional initial `filter` becomes the mark’s `when` condition and runs before the derived columns. Use either `filter` or `when` for a given mark. Each `mutate` adds one immutable name visible to later stages of that series. A derived name cannot replace an input or previous binding. A filtered sample leaves a gap in this series alone.

The compiler expands the derived columns to ordered `let` bindings in each coordinate. Even unused bindings are checked and evaluated. Formatting and exporting show ordinary calls, bindings and mark guards. Pipelines share the graph identity and nesting limits of their expanded versions. Outside a mark pipeline, `rows`, `filter` and `mutate` remain available as ordinary identifiers.

### Grouped measurements

The table pipeline starts with `data rows`. Grouped reducers share a source column and produce one result per represented group. A separate mark expression can use the named output columns. In the [mean error example](../viz/examples/mean_error.viz), `group_index` refers to the order after sorting.

```viz
pub chart mean_error(species: String, petal: f64) {
    missing reject;
    axes "Species", "Length (cm)";
    data rows
        |> group_by(species)
        |> summarize(center = mean(petal), error = se(petal))
        |> arrange(center);
    interval(group_index, center, error) as "Mean ± SE";
}
```

Both [sample spread reducers](deviation.md) require two observations per group. `sd` measures sample standard deviation and `se` measures standard error of the mean. An explicit [quantile](quantiles.md) uses an ordered CPU reduction with a probability in [0, 1]. Inspect the chart graph for the checked reference helpers and any eligible device stages.

### Floating point and geometry

A finite `f64` uses binary64 arithmetic. Write `1.0`, `-0.0`, `1e-6` or `2f64`. The compiler retains the sign of zero, though the two zeros compare equal. The checker rejects mixing `i64` and `f64` in an expression. An `f64` parameter accepts finite JSON numbers, including numbers written without a decimal point.

```viz
pub fn length(x: f64, y: f64) -> f64 {
    sqrt(x * x + y * y)
}

law along_axis(n: i64 in -20..=20) {
    let x = to_float(n);
    length(x, 0.0) == fabs(x)
}
```

| Built-in | Inputs | Result, always `f64` |
| --- | --- | --- |
| `to_float` | One `i64` | Convert to binary64. Integers above 2⁵³ in magnitude may lose precision. |
| `sqrt`, `fabs` | One `f64` | Square root or absolute value |
| `floor`, `ceil` | One `f64` | Round toward negative or positive infinity |
| `fmin`, `fmax` | Two `f64` | Smaller or larger operand, taking the first on ties |

Floating-point results must stay finite at each step. Dividing or taking a remainder by either zero, taking a square root of a negative number, or overflowing triggers `E_TRAP` in the interpreter and a panic in generated Rust. For instance, `length` can overflow when squaring a very large coordinate. Rust argument and import-return checks also reject infinities and NaN inside nested `Result` values. Equality is exact. For an approximate check, choose a tolerance appropriate to the data, such as `fabs(actual - expected) <= 1e-6`.

## Contracts and laws

`requires` clauses run before a function body. `ensures` clauses run after it and can read the returned value as `result`. Both can read parameters and call pure functions. Clauses of each kind run in declaration order and must evaluate to `bool`. They cannot use `?`. Contract violations and arithmetic traps produce interpreter diagnostics or a panic in generated Rust. Use `Result` for failures a caller should handle.

`check` type-checks every clause and exercises the clauses reached by laws. A law is a pure boolean check, never a callable function. It enumerates every combination of its declared inputs in parameter order, varying the last parameter fastest. Law parameters accept only bounded integers and booleans. Integers run from the lower to the upper bound inclusive. Booleans run from `false` to `true`. A parameterless law runs once. Empty ranges are invalid. A false predicate, trap or failed precondition fails the case. The first counterexample stops the check.

The compiler also emits laws as Rust tests. A passing law establishes its predicate over the specified finite domain. Review what the predicate leaves open. In `split.viz`, both postconditions on `half` would allow always returning zero. The rounding law rejects that implementation as soon as `cents` reaches 2.

### Protecting the expected behavior

Use `spec fn` to share a rule across laws and contracts. For example, replace the `round_down` law in `split.viz` with these definitions.

```viz
spec fn is_half(cents: i64, paid: i64) -> bool {
    paid >= 0 && paid <= cents && cents - paid >= paid && cents - paid - paid < 2
}

law round_down(cents: i64 in 0..=100) {
    is_half(cents, half(cents))
}
```

A specification helper can have its own contracts. It cannot declare `needs` or call ordinary functions or Rust imports. It can call other specification helpers. Ordinary functions, contracts and laws can call it. In the checked store, an implementation proposal can change `half` while the predicate `is_half` stays protected. Changing the predicate requires a separate requirements proposal.

The original rounding law uses `(paid + 1) * 2`, which can overflow for a correct split of the largest possible integer. The helper uses subtraction guarded by short-circuit conditions. This makes it safe to use for larger amounts.

To check every admissible input in the solver’s model, add `ensures is_half(cents, result)` to `half` and run `cargo run --quiet --locked -- prove split.viz half` with Z3 on `PATH`. The optional solver supports pure functions using `i64` and `bool`. The proof concerns the contract on `half`. It does not cover the Rust backend or the `Result`-returning `share`.

## Calling Rust

```viz
rust fn bound(x: i64, lo: i64, hi: i64) -> i64 needs [Numeric] = num_traits::clamp;

pub fn volume(x: i64) -> i64 needs [Numeric] {
    bound(x, 0, 100)
}
```

Every caller must declare at least the capabilities of each callee, even for a conditional call. Capabilities are distinct labels supplied by the project. The compiler checks their propagation and trusts the Rust declaration. It cannot inspect host behavior. Only pure viz-lang functions run in the interpreter or appear in laws and contracts.

Use a qualified path such as `crate::read_subtotal`, `super::read` or `num_traits::clamp`. Bare names, `self::`, a leading `::` and explicit generic arguments are invalid. The Rust compiler resolves the path and checks that the item fits the declared safe function pointer type. Cargo supplies dependencies. Run `cargo test --locked -p direct` for the [direct crate example](../examples/direct/volume.viz). See the [migration example](../examples/migration/README.md) for an adapter around borrowed data and crate-specific types.

## Diagnostics and current limits

The CLI takes arguments as a positional JSON array. Encode a `Result` as a single-key object with `Ok` or `Err`. CLI failures exit nonzero and write a JSON diagnostic to stderr. Use `code` for routing, `definition` when available and `location` for one-based parser positions. Law counterexamples include `details.inputs`.

| Diagnostic | What to inspect |
| --- | --- |
| `E_PARSE`, `E_BIND`, `E_UNKNOWN` | Syntax, variable scope and unresolved function names |
| `E_TYPE`, `E_ARITY`, `E_INFER`, `E_TRY` | Expected types, argument count and error propagation |
| `E_EFFECT`, `E_CYCLE`, `E_LAW_CALL`, `E_SPEC` | Capability declarations, recursion, calls to laws and dependencies of specification helpers |
| `E_ARG`, `E_TRAP`, `E_REQUIRES`, `E_ENSURES`, `E_LAW` | JSON inputs, arithmetic, contracts and law counterexamples |
| `E_LIMIT` | Dependency depth, domain size or evaluation budget |

| Resource | Current maximum |
| --- | --- |
| Source | 1 MiB and 100,000 token trees, counting groups and contents |
| Numeric literal | 128 bytes |
| Parameters | 32 per function or import, 16 per law |
| Nesting | 32 delimiter groups, 16 nested `Result` types, 48 expression levels, 48 definitions on a dependency path |
| Law domain | 100,000 input combinations per law |
| Interpreter | 96 nested expression evaluations and 10 million expression steps per call from the CLI or per entire law |

The current language has no user-defined types, pattern matching, loops, mutation, recursion, references or general Rust syntax. Keep those operations in the Rust host. The [Blood research notes](research/blood.md) describe design ideas beyond this implemented subset.
