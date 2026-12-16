# Source index for the coding-agent language article

Reviewed 2026-12-16 UTC. These 46 links follow the supplied order. The first link in each row is the original destination. Additional links point to relevant passages, recovered documentation or later versions. The recommendations are our interpretation for viz-lang.

Read [John A. De Goes’s article on Ziverge](https://www.ziverge.com/blog/does-your-coding-agent-need-its-own-programming-language) alongside the [original X article](https://x.com/jdegoes/article/2126322477395562615). The web reader could not render X directly. We inspected the public page metadata for the profiles and posts, checked the cover image and used a [readable copy](https://xitter.gq/jdegoes/article/2126322477395562615) for context. The analytics link required sign-in.

For the design analysis, see [Blood and Rust migration](blood.md), [definition graphs and concurrent changes](graphs.md) and [requirements and verification](verification.md).

## The debate and the cost of switching

| # | Original link | Finding and relevance to viz-lang |
| ---: | --- | --- |
| 1 | [Article cover on X](https://x.com/jdegoes/article/2126322477395562615/media/2126321260992860160) | The [cover illustration](https://pbs.twimg.com/media/HYI168_XEAAi-T8?format=jpg&name=small) shows a red block emerging from a black geometric form. It contains no technical claims. |
| 2 | [Post analytics on X](https://x.com/jdegoes/status/2126322477395562615/analytics) | Redirected to sign-in. View and like counts remain unverified and play no role in the design. |
| 3 | [Kit Langton](https://x.com/kitlangton) | The profile identifies his OpenCode and Blood work. The [announcement thread](https://xitter.gq/kitlangton/status/2119137520529375499) puts the individual replies below in context. |
| 4 | [OpenCode](https://opencode.ai/) | A coding agent with interactive and programmatic interfaces. Aim for a tool an agent can invoke from an ordinary project directory and a human can inspect. |
| 5 | [Cause & Effect, episode 8](https://effect.website/podcast/episodes/effectifying-opencode-with-kit-langton) | At 17:38–17:50 Langton describes keeping Hono and Effect implementations side by side and routing through a feature flag. This is a concrete precedent for migrating one Rust entry point at a time. |
| 6 | [Effect](https://effect.website/) | The type separates a value, expected failures and required services. In [v3, default services](https://effect.website/docs/v3/requirements-management/default-services) can supply a clock or randomness implicitly. Track such inputs before reusing test results. |
| 7 | [TypeScript](https://www.typescriptlang.org/) | Existing JavaScript gets a typed layer. [Declaration merging](https://www.typescriptlang.org/docs/handbook/declaration-merging.html) illustrates why source boundaries can differ from semantic ones. Keep Rust name resolution with rustc at the host boundary. |
| 8 | [Blood announcement](https://x.com/kitlangton/status/2119137520529375499) | Langton proposes SQLite-backed content addressing, worktrees and semantic merging. Treat those as design goals. Check [the project’s release notes](https://blood-lang.org/changelog.md) for shipped tools. |
| 9 | [Migration goal](https://x.com/kitlangton/status/2119140999624904888) | Langton sets a six-month ambition for much of Anomaly’s code. The [follow-up](https://xitter.gq/kitlangton/status/2119140999624904888) ties it to team adoption. Choose a small, reversible pilot. |
| 10 | [Anomaly](https://anoma.ly/) | The company links to OpenCode. This establishes project context. It supplies no evidence that a full migration has taken place. |
| 11 | [Michael Arnaldi](https://x.com/MichaelArnaldi) | The profile identifies his role in Effect. The next link gives the specific objection raised in the article. |
| 12 | [Arnaldi’s reply](https://x.com/MichaelArnaldi/status/2119153433823350829) | The reply questions the cost of successive rewrites. Measure the expense of integration, CI and review before and after migrating a function. |
| 13 | [Ziverge](https://ziverge.com/) | Redirects to the [publisher](https://www.ziverge.com/). De Goes discloses an Effect partnership in the article. Its CI cost is one project’s experience. |
| 14 | [Rust](https://www.rust-lang.org/) | Keep Cargo and existing crates. The [Cargo compatibility guide](https://doc.rust-lang.org/cargo/reference/semver.html) gives examples of public API changes that break callers. |

## How to reuse work safely

| # | Original link | Finding and relevance to viz-lang |
| ---: | --- | --- |
| 15 | [Unison](https://www.unison-lang.org/) | The codebase manager guides refactoring against a checked codebase. [Its testing guide](https://www.unison-lang.org/docs/usage-topics/testing/) separates cached tests from those that may perform I/O. |
| 16 | [Unison’s content model](https://www.unison-lang.org/docs/the-big-idea/) | A definition references dependencies by hash, with human names stored separately. Changing a dependency’s implementation can invalidate evidence even if its signature holds. |
| 17 | [SQLite](https://sqlite.org/) | An embedded store can publish a checked snapshot atomically. [Isolation](https://sqlite.org/isolation.html) serializes writes. [Write-ahead logging](https://sqlite.org/wal.html) requires processes on the same host. |
| 18 | [Langton on sharing](https://x.com/kitlangton/status/2119523808847777877) | A single definition is the proposed unit of reuse across machines. A remote result also needs a known checker, settings, input set and provenance. |
| 19 | [LLVM](https://llvm.org/) | Provides reusable optimization and code generation infrastructure. Emitting Rust initially leaves host compilation and crate linkage to the Rust toolchain. |
| 20 | [Langton on build modes](https://x.com/kitlangton/status/2119522223459602838) | Langton describes interpreted feedback and LLVM release builds. He labels Cranelift development builds a possibility. Compare interpreter and compiled results before trusting either path. |
| 21 | [Vera](https://veralang.dev/) | Pairs mandatory contracts with typed effects, structural references and verification. Report what the solver established and what still requires execution. |
| 22 | [Vera language server](https://github.com/aallan/vera/blob/main/LSP_SERVER.md) | [The reviewed revision](https://github.com/aallan/vera/blob/8eb5f0d8db70a90fa15cf99126ec79c9d8319de8/LSP_SERVER.md#L148-L267) documents live proof reuse, speculative edits and a proposal gate. Show removed obligations in previews and protect them during implementation edits. |
| 23 | [MoonBit](https://www.moonbitlang.com/) | The project links to its toolchain documentation. The build, IDE and proof workflows below answer different questions about an edit. |
| 24 | [Moon build tutorial](https://docs.moonbitlang.com/en/latest/toolchain/moon/tutorial.html) | The nightly guide describes parallel incremental builds using n2. Count checks avoided independently of the speed gained by running checks in parallel. |

## How agents inspect and edit programs

| # | Original link | Finding and relevance to viz-lang |
| ---: | --- | --- |
| 25 | [Vercel Labs](https://github.com/vercel-labs) | The organization behind [zerolang](https://github.com/vercel-labs/zerolang). Versioned references matter because the project’s design changed. |
| 26 | [Zero](https://zerolang.ai/) | The current site focuses on executable artifacts. The [v0.10.0 release](https://github.com/vercel-labs/zerolang/releases/tag/v0.10.0) and [artifact contract](https://github.com/vercel-labs/zerolang/blob/v0.10.0/docs/artifact-contract.md) define verified revisions and receipts. |
| 27 | [Zero graph architecture](https://zerolang.ai/concepts/graph-architecture) | Returned 404. The [v0.3.4 architecture](https://github.com/vercel-labs/zerolang/blob/v0.3.4/docs/articles/concepts/graph-architecture.md) describes the article’s model of checked graph edits and readable source projections. |
| 28 | [Zero CLI](https://zerolang.ai/cli) | Redirects to the [current CLI](https://zerolang.ai/docs/cli). The [v0.3.4 CLI](https://github.com/vercel-labs/zerolang/blob/v0.3.4/docs/articles/cli-reference.md) documents graph queries, dry runs and stale hash rejection. Require behavior checks after structural checks. |
| 29 | [MoonBit Agent IDE](https://docs.moonbitlang.com/en/stable/toolchain/moonide/index.html) | Symbol lookup, reference queries, outlines and rename previews help agents edit with less context. Resolve ambiguous names using scope and source location. |
| 30 | [Zero diagnostics](https://zerolang.ai/diagnostics) | Returned 404. The [v0.3.4 diagnostics guide](https://github.com/vercel-labs/zerolang/blob/v0.3.4/docs/articles/diagnostics.md) separates error codes, spans, suggested fixes and repair plans. Return actionable data without applying a fix implicitly. |

## Which requirements can machines check?

| # | Original link | Finding and relevance to viz-lang |
| ---: | --- | --- |
| 31 | [Bend](https://bend-lang.com/) | The project recommends keeping rules in `LAWS.bend` and checking `PROOF.bend` after editing. Distinguish the proposition from the submitted proof. |
| 32 | [Victor Taelin](https://x.com/VictorTaelin) | Author profile linked by De Goes. The repository and guide below document the actual workflow. |
| 33 | [Bend 2 repository](https://github.com/bendlang/bend) | The [pinned guide](https://github.com/bendlang/bend/blob/48afbdd350767bbe9ca69c0ee21efcd7d8ff11f1/guide/GUIDE.md#L319-L332) describes the optional proof recheck. Keep translation assumptions visible and test generated code against the specification. |
| 34 | [Z3](https://github.com/Z3Prover/z3) | The theorem prover used by Vera. Its [bit-vector theory](https://microsoft.github.io/z3guide/docs/theories/Bitvectors/) can model fixed-width arithmetic. A checked operation also needs an explicit overflow condition. |
| 35 | [Vera design](https://github.com/aallan/vera/blob/main/DESIGN.md) | `requires`, `ensures` and effects express the interface. The [implementation notes](https://github.com/aallan/vera/blob/8eb5f0d8db70a90fa15cf99126ec79c9d8319de8/README.md#L212) distinguish a runtime check from an unsupported obligation lacking a guard. |
| 36 | [MoonBit verification](https://docs.moonbitlang.com/en/stable/language/verification.html) | The stable manual labels `moon prove` experimental. Record which packages and hypotheses the proof assumes and whether its arithmetic model matches the executable. |
| 37 | [Why3](https://www.why3.org/) | A verification platform that translates obligations for external provers. A reproducible result needs the generated obligation and the exact prover configuration. |

## How updates preserve a working system

| # | Original link | Finding and relevance to viz-lang |
| ---: | --- | --- |
| 38 | [Unison updates](https://unison-lang.org/blog/new-update-process) | The [canonical preview](https://www.unison-lang.org/blog/new-update-process/) and [current workflow](https://www.unison-lang.org/docs/usage-topics/workflow-how-tos/update-code/) show automatic propagation when possible and an isolated branch for repairs. |
| 39 | [Epic Games](https://www.epicgames.com/) | Redirects to the game store. Use Epic’s developer documentation for language behavior. |
| 40 | [Verse in Fortnite](https://dev.epicgames.com/documentation/fortnite/verse) | Epic describes a statically checked gameplay language. [Failure contexts](https://dev.epicgames.com/documentation/fortnite/basics-of-writing-code-9-failure-and-control-flow-in-verse) can roll back supported operations. A database transaction cannot undo arbitrary Rust I/O. |
| 41 | [Road to Unreal Engine 6](https://www.unrealengine.com/news/the-road-to-ue-6) | Epic describes distributed rollback, object movement and replay as prototype work. Treat it as inspiration for optimistic validation of concurrent changes. |
| 42 | [Book of Verse on evolution](https://verselang.github.io/book/18_evolution) | The chapter discusses preserving compatibility, including unreleased features. [Epic documents narrower checks](https://dev.epicgames.com/documentation/fortnite/using-persistable-data-in-verse) on published persistent data. Specify the exact interfaces viz-lang protects. |

## Which parts of the ecosystem should survive?

| # | Original link | Finding and relevance to viz-lang |
| ---: | --- | --- |
| 43 | [Git](https://git-scm.com/) | A distributed history for human review and text exchange. Recheck imported edits against the current semantic state after a clean textual merge. |
| 44 | [npm](https://www.npmjs.com/) | The homepage returned HTTP 403. The [official manual](https://docs.npmjs.com/about-npm/) describes its CLI, registry and website. Preserve Cargo’s package ecosystem for the analogous Rust workflow. |
| 45 | [JavaScript on MDN](https://developer.mozilla.org/en-US/docs/Web/JavaScript) | [Dynamic import](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Operators/import) can defer loading until runtime. The broader lesson is to identify dependencies invisible to a static graph and restrict reuse accordingly. |
| 46 | [Lean manufacturing](https://en.wikipedia.org/wiki/Lean_manufacturing) | The encyclopedia introduces the analogy. [Toyota’s explanation of jidoka](https://global.toyota/en/company/vision-and-philosophy/production-system/) motivates stopping defective work early. Independent integration tests still cover behavior outside the local gate. |
