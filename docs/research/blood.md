# What viz-lang can learn from Blood

Research snapshot, 2026-12-16 UTC. This walkthrough covers Kit Langton and Anomaly's [Blood](https://blood-lang.org/). The viz-lang recommendations below are design targets. Check the project documentation for implementation status.

**Start with one Rust function whose callers should stay put.** A successful migration should preserve its observable behavior, let an agent discover the relevant constraints, and show a reviewer which checks justify switching implementations. Blood's most relevant idea is making the function a unit of both programming and verification.

## What was public

| Evidence | What it establishes |
| --- | --- |
| [Agent documentation index](https://blood-lang.org/llms.txt) and [release notes](https://blood-lang.org/changelog.md) | The project published binaries, tool manuals, release information and code excerpts for five utilities. The December 11 notes include bug fixes. |
| [Language overview](https://blood-lang.org/index.md) and [repository README at the reviewed revision](https://github.com/anomalyco/blood/blob/5a34411bb54248d821159028fedd37de91f726ec/README.md) | The authors describe a self-hosting compiler, a typed store keyed by definition, ownership and effects. At review time the full language reference, compiler and standard library source were still forthcoming. |
| [Announcement](https://x.com/kitlangton/status/2119137520529375499), [build modes](https://x.com/kitlangton/status/2119522223459602838), [sharing work](https://x.com/kitlangton/status/2119523808847777877) and [migration goal](https://x.com/kitlangton/status/2119140999624904888) | Langton describes SQLite, semantic merging, cheap worktrees, metaprogramming, interpreted feedback, LLVM release builds and sharing computed definitions. The six-month rewrite is an aspiration. The [public thread mirror](https://xitter.gq/kitlangton/status/2119137520529375499) provides the discussion in context. The [source index](links.md) records the direct metadata checks. |

[John A. De Goes's article](https://www.ziverge.com/blog/does-your-coding-agent-need-its-own-programming-language) takes a further step. It proposes an environment where protected requirements, project policy and concurrency checks govern each accepted edit. Those are useful requirements for viz-lang. The article's hypothetical TypeScript system does not establish that Blood implements them.

## Which ideas deserve new language features?

- **Familiar Rust at the boundary.** In [his discussion of compilation](https://xitter.gq/kitlangton/status/2119522223459602838), Langton links Steve Klabnik's essay [The language strangeness budget](https://steveklabnik.com/writing/the-language-strangeness-budget/). Keep signatures and module integration recognizable to Rust reviewers. Spend the learning effort on effects, requirements and checked edits.
- **Safe value semantics.** [Blood](https://blood-lang.org/) advertises lexical ownership, no garbage collector, native and WebAssembly targets, and no user `unsafe`. For viz-lang, generate ordinary safe Rust, document copies and moves, and let rustc check the generated host module. A dependency can use [unsafe internals behind a safe interface](https://doc.rust-lang.org/book/ch20-01-unsafe-rust.html). Scope the safety claim accordingly.
- **Exploration with a clear endpoint.** Langton [also describes hot reload and typed holes](https://xitter.gq/kitlangton/status/2119166995212247338). A private draft could give agents a list of missing bodies and expected types. Keep unfinished definitions out of an accepted snapshot, even if today's tests never reach them.

## Walk through the three language demos

1. **Ask what a call can do.** In the [typed effects demo](https://blood-lang.org/), saving a note uses a filesystem and a clock. The test supplies memory storage and a fixed time. Adding a network call exceeds the declaration. The [bdu scanner](https://blood-lang.org/bdu) shows two distinct questions in a real signature. Which services does it need (`needs`)? Which errors can it return (`fails`)? An agent should be able to query both before editing a caller. A Rust [`Result<T, E>`](https://doc.rust-lang.org/std/result/) describes success and failure. It says nothing about clock reads or file writes. A Rust adapter needs its own reviewed effect declaration. Treat opaque calls as ineligible for deterministic replay by default.

2. **Ask what has actually been proved.** The [refinement demo](https://blood-lang.org/) uses a fact about remaining bytes to justify a vector read and an index advance. The [bgrep examples](https://blood-lang.org/bgrep) pair a vector loop with linear file descriptors and fake filesystems. These are distinct guarantees. Numeric bounds need a proof that accounts for integer overflow. A linear resource needs a check on every exit path. Rust permits [skipping destructors](https://doc.rust-lang.org/std/mem/fn.forget.html), so generating safe Rust alone cannot establish the latter. Keep checked operations until a verifier can discharge the obligation. Report a passing example, a runtime contract, a finite-domain check and a general proof separately.

3. **Ask what a change invalidates.** The [recheck demo](https://blood-lang.org/) illustrates reuse across functions. The [overview](https://blood-lang.org/index.md) reports 32 ms for one edit. We did not reproduce that timing. For viz-lang, distinguish a public signature from an implementation hash that includes resolved dependencies. A body edit can preserve a caller's type while changing the answer to a test. Include the checker version, settings, relevant fixtures and assumptions in evidence keys. Keep a separate identity for Rust artifacts, including the toolchain, target, features and resolved dependencies. [Cargo's build scripts](https://doc.rust-lang.org/cargo/reference/build-scripts.html) may have further inputs.

## Read the five tool pages as migration studies

The interesting question for each tool is how to establish parity. All results below are the authors' reports. We read the documentation and excerpts without installing the binaries or reproducing the benchmarks.

| Study | What to carry into a Rust migration |
| --- | --- |
| [bgrep](https://blood-lang.org/bgrep) · [manual](https://blood-lang.org/bgrep.md) | Validate output before timing. Cover unsupported flags and encodings. Distinguish ordered output from a parallel search where order is unspecified. |
| [bfd](https://blood-lang.org/bfd) · [manual](https://blood-lang.org/bfd.md) | The work-stealing traversal can change output order. Sort only where the API permits it. Include cancellation and broken-pipe cases alongside the successful walk. |
| [bdu](https://blood-lang.org/bdu) · [manual](https://blood-lang.org/bdu.md) | Duplicate hard links make a naïve sum wrong. Preserve a domain invariant across traversal orders. Report the system dependency and its failure mode. |
| [bjq](https://blood-lang.org/bjq) · [manual](https://blood-lang.org/bjq.md) | A specialized query path should preserve output bytes and exit status. Try malformed input, unsupported constructs and depth limits. Document where streaming gives way to buffering. |
| [bawk](https://blood-lang.org/bawk) · [manual](https://blood-lang.org/bawk.md) | Compare specialized execution with a reference evaluator. The reported GoAWK corpus differences include diagnostics, limits and statuses. A matching happy-path value covers only part of compatibility. |

## A design test for viz-lang

Imagine a Rust library with a public `invoice_total` and a private `discount`. Move the discount calculation first. Keep the original function available in tests as an oracle. Generate a Rust module for the host crate using [Cargo's code-generation pattern](https://doc.rust-lang.org/cargo/reference/build-script-examples.html). Keep dependency resolution with [Cargo](https://doc.rust-lang.org/cargo/reference/resolver.html). An adapter can encapsulate crate-specific types and borrowing.

1. Record the public signature and a human-owned law that the total stays within the original nonnegative subtotal. Include rounding examples, a zero subtotal and the largest representable input. The law alone admits an implementation that always returns zero.
2. Give two agents the same snapshot. One migrates `discount`. The other changes an unrelated renderer. Both should be able to land if their dependencies and checks still hold.
3. Repeat with the second agent changing the rounding helper used by `discount`. The first proposal should report the changed dependency, then require fresh evidence. A type-compatible edit can still break the examples.
4. Reject an implementation edit that removes the troublesome example. A deliberate requirements change deserves a separate review. Report changes to behavior, dependencies, effects and evidence together.
5. Compare the old Rust, interpreted viz-lang and generated Rust results over the same fixtures wherever each can run. Keep Cargo integration tests for the actual host. Measure cold builds, warm repeat checks and affected tests separately.

For a real pilot, collect the crate revision, Cargo lockfile and feature set, supported targets, downstream tests, representative fixtures and the maintainer's compatibility rules. Compare those same inputs before deciding to migrate another function. A standalone utility benchmark cannot measure the cost of safely landing a change in an existing Rust library.
