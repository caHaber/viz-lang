# What a passing check means

Research notes for viz-lang, 16 December 2026 UTC. The design recommendations below
describe what an agent should be able to rely on. They are separate from the
features implemented by this version of the compiler.

Start with the transfer example in [John A. De Goes’s article](https://www.ziverge.com/blog/does-your-coding-agent-need-its-own-programming-language).
Suppose a transfer of 3 from the first of two accounts holding 7 and 4 returns
the same balances. A check that the sum stays 11 passes. **The transfer did
nothing.** A human must decide whether the rule captures the intended change
before an agent optimizes for it.

## 1. State the rule independently

[Bend 2](https://bend-lang.com/) separates the proposition in `LAWS.bend` from
the implementation and the proof term in `PROOF.bend`. The
[Bend guide](https://github.com/bendlang/bend/blob/48afbdd350767bbe9ca69c0ee21efcd7d8ff11f1/guide/GUIDE.md#L319-L332)
describes running `bend PROOF.bend` after changes. The optional `--verdict`
rechecks a translation with a small [kernel formalized in Lean](https://github.com/bendlang/bend/blob/48afbdd350767bbe9ca69c0ee21efcd7d8ff11f1/bend2/bendtt.lean).
The guide identifies the translation as a trust assumption. The
[repository’s limitations](https://github.com/bendlang/bend/blob/48afbdd350767bbe9ca69c0ee21efcd7d8ff11f1/README.md#L251-L252) also flag possible
differences between language semantics and compiled execution.

One useful detail lives in the examples. A demo separates its
[specification helpers](https://github.com/bendlang/bend/blob/48afbdd350767bbe9ca69c0ee21efcd7d8ff11f1/demos/app_slash_boss_3d/SPEC.bend)
and lists the behaviors its [laws leave open](https://github.com/bendlang/bend/blob/48afbdd350767bbe9ca69c0ee21efcd7d8ff11f1/demos/app_slash_boss_3d/LAWS.bend#L13-L19).
That gives a reviewer a finite list of decisions to consider.

**For viz-lang**, protect the predicate, its input domain and the helpers that
define the expected result. An implementation edit could otherwise make a
predicate like `conserved(before, after)` always return true. Give a requirement
change its own reviewable operation. Keep the implementation under test editable.
Changing it should invalidate the evidence, even when its type stays the same.

For the transfer, assume two distinct accounts with balances `a` and `b`.
The balances and amount `n` range from zero to `MAX`, the largest signed
64-bit integer.

| Condition | Required observation |
| --- | --- |
| `n <= a` and `n <= MAX - b` | Success with balances `a - n` and `b + n` |
| Insufficient funds or destination overflow | Failure with both balances unchanged |
| Any successful transfer | Combined balance preserved, using a wider integer for the comparison |

The last row is redundant mathematically, but useful as an independent check.
For `a = MAX`, `b = 1`, `n = 1` both new balances fit and their sum exceeds
`MAX`. A signed 64-bit sum inside the check itself would reject a valid case.
Persistence, concurrent withdrawals and duplicate requests remain outside
this model. They need additional requirements.

### Try to break the specification

Shrink `MAX` to 7 and enumerate all 512 triples. Give a deliberately broken
implementation the right success and failure conditions, then make it return
the original balances on every successful call. All 204 successes conserve
the total. The exact balance rule catches 140 wrong answers. The other 64
successes transfer zero. This small experiment exercises the specification
itself and makes no claim about all 64-bit inputs.

Reproduce the count with Python 3.

```python
from itertools import product

limit = 7
successes = conserved = wrong = 0
for a, b, n in product(range(limit + 1), repeat=3):
    if n > a or n > limit - b:
        continue
    successes += 1
    debit, credit = a, b  # Deliberate bug
    conserved += debit + credit == a + b
    wrong += (debit, credit) != (a - n, b + n)
assert (successes, conserved, wrong) == (204, 204, 140)
```

## 2. Ask what changed before committing

[Vera](https://veralang.dev/) combines
[preconditions, postconditions and explicit effects](https://github.com/aallan/vera/blob/8eb5f0d8db70a90fa15cf99126ec79c9d8319de8/DESIGN.md#L21-L26)
with [Z3](https://github.com/Z3Prover/z3). Its
[implementation notes](https://github.com/aallan/vera/blob/8eb5f0d8db70a90fa15cf99126ec79c9d8319de8/README.md#L212)
distinguish a discharged obligation, a check actually emitted into the program,
and an unsupported obligation with no guard. A warning for the last case
matters even when the build succeeds. Vera also checks for impossible
premises. A transfer law restricted to `n > 0` and `n < 0` would otherwise
hold for every admissible input because there are none.

The [language server](https://github.com/aallan/vera/blob/8eb5f0d8db70a90fa15cf99126ec79c9d8319de8/LSP_SERVER.md#L148-L267)
offers `vera/speculativeEdit` to inspect the difference and `vera/proposeEdit`
to conditionally apply it. The live session reuses structural evidence and
excludes timeouts. In modular reasoning callers rely on callee contracts, so a
contract edit can force caller proofs to run again. The documented gate tracks
lost proofs but permits removing obligations. That distinction is important
when the project also wants to protect requirements.

**For viz-lang**, compare obligations by stable identity. Keep line numbers for
diagnostics. A blank line must never hide a regression. Include removed
requirements in the preview, revalidate against the current snapshot on apply,
and report the smallest failing input available. An executable test reads the
actual callee behavior, so rerun it on a transitive body change even where a
modular proof could be reused.

## 3. Match the model to the executable

[MoonBit’s experimental verification guide](https://docs.moonbitlang.com/en/stable/language/verification.html)
separates ordinary package checking from `moon prove`. Proof-enabled packages
lower to [Why3](https://why3.org/), which sends verification conditions to
external provers. Targeting one package assumes its dependencies. The guide
also flags axioms and mathematical integers as assumptions. An equation over
unbounded integers can hold while the executable overflows.

**For viz-lang**, define the integer behavior once. Cargo’s
[default profiles](https://doc.rust-lang.org/cargo/reference/profiles.html#overflow-checks)
use different overflow settings. A checked operation such as
[`i64::checked_add`](https://doc.rust-lang.org/std/primitive.i64.html#method.checked_add)
gives a Rust backend an explicit branch on overflow. Test generated Rust and
the interpreter with the same edge cases, including division by zero and
[`MIN / -1`](https://doc.rust-lang.org/reference/expressions/operator-expr.html#overflow).

Two possible extensions merit a small experiment before adoption.

- Encode pure expressions using [Z3 bit-vectors](https://microsoft.github.io/z3guide/docs/theories/Bitvectors/).
  Include explicit conditions for overflow and exceptional paths. Proving an
  equation modulo the word size alone cannot establish that a checked
  operation succeeds.
- Check generated Rust directly with [Kani](https://model-checking.github.io/kani/).
  A harness could compare the original Rust function to its replacement.
  Record the input restrictions and loop bounds. Check that success and
  failure paths remain reachable since
  [contradictory assumptions can exclude every input](https://model-checking.github.io/kani/faq.html).

## 4. Decide when evidence can be reused

[Effect’s type](https://effect.website/docs/v3/getting-started/the-effect-type)
tracks a successful value, expected errors and context the caller must supply.
The [v3 default services](https://effect.website/docs/v3/requirements-management/default-services)
include time and randomness. The v4 APIs for
[`Clock.currentTimeMillis`](https://effect.website/docs/v4/api/effect/Clock)
and [`Random.next`](https://effect.website/docs/v4/api/effect/Random)
also expose these operations without an explicit service requirement.
An empty requirements parameter alone says little about reproducibility.

**For viz-lang**, treat an opaque Rust call anywhere in the dependency chain
as a reason to withhold deterministic test reuse. A Rust signature cannot
tell an agent whether the function reads the clock. Where possible, pass the
timestamp or seed as an ordinary value to a pure function. Include the value
in its test inputs.

| Evidence | What the reviewer can conclude |
| --- | --- |
| Type check | The definition satisfies the checker’s static rules under the recorded declarations. |
| Example or sampled test | The observed cases passed. Record the fixtures, generator and seed where relevant. |
| Exhaustive finite check | Every case in the stated domain passed. Show the domain, the count and any preconditions used to restrict it. |
| Runtime guard | The executable checks the predicate when control reaches it. |
| Solver result | The encoded obligation follows under the stated assumptions if the solver discharged it. Preserve the model and tool versions. |
| Timeout, unsupported operation or missing evidence | The obligation remains open. A policy requiring proof must refuse this result. |

For reusable evidence, identify the obligation, its transitive implementation
and specification dependencies, inputs, checker version and settings. Add the
target, backend and relevant build inputs when evaluating generated code.
Record whether the result was reused. A cache hit inherits the original
evidence’s scope.

## 5. Migrate one callable boundary at a time

In [Cause & Effect episode 8](https://effect.website/podcast/episodes/effectifying-opencode-with-kit-langton)
at 17:38, Kit Langton describes maintaining two router implementations and
selecting one with a feature flag. Apply that idea inside a Rust crate. Keep
the public Rust entry point, run both pure implementations on shared fixtures,
and compare their outputs against the independent requirements. Switch the
entry point after checking parity and reviewing intentional differences.
For operations with side effects, compare the decisions before executing a
single write. Running the original and migrated transfer against live accounts
would debit the sender twice.
