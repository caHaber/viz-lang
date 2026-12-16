# How should two agents change the same program?

Research notes, 16 December 2026. The recommendations and acceptance cases below are design targets for viz-lang. They do not assert that a particular release implements each one.

John A. De Goes asks [whether a coding agent needs its own language](https://www.ziverge.com/blog/does-your-coding-agent-need-its-own-programming-language). His strongest example for viz-lang is a group of agents working on separate HTTP handlers that all depend on the same models. Splitting the files across workers left the team to reconcile the models later. His team's CI bill and agent counts are anecdotes. Measure viz-lang against a real mixed-language workload before forecasting savings.

The [original article](https://x.com/jdegoes/article/2126322477395562615) links to individual technical references. We used a [readable copy](https://xitter.gq/jdegoes/article/2126322477395562615) to recover those destinations, then checked the project documentation. Two details matter when reading it today. Zero changed its program representation after publication, and Epic describes distributed object migration as prototype work.

## A worked example of a semantic conflict

Suppose two functions grant independent discounts. An executable requirement caps their sum at 100.

| State | Member | Seasonal | Sum | Outcome |
| --- | ---: | ---: | ---: | --- |
| Shared snapshot | 40 | 40 | 80 | Accepted |
| Agent A's proposal on that snapshot | 60 | 40 | 100 | Passes |
| Agent B's proposal on that snapshot | 40 | 60 | 100 | Passes |
| B applied after A | 60 | 60 | 120 | Reject |

Neither agent overwrote the other's definition. Both preserved every signature. A gate that only compares the hashes of the functions being replaced still admits the error. The requirement depends on both functions, so the second proposal must either detect its stale assumption or run the requirement against the combined candidate. The rejection should identify the requirement, the two values and the revision it checked. A change to an unrelated label can still proceed after revalidation.

## What other systems actually offer

### Unison separates names, behavior and updates

[Unison's content model](https://www.unison-lang.org/docs/the-big-idea/) represents local variables by position and references by dependency hash. A namespace stores human names separately. A change to a callee's body therefore changes the identity of its callers, even if their text is untouched. The [hash reference](https://www.unison-lang.org/docs/language-reference/hashes/) treats mutually recursive definitions as a group with indexed members. A naïve procedure that recursively hashes each neighbor would never finish on this graph.

The [update preview](https://www.unison-lang.org/blog/new-update-process/) and [current workflow](https://www.unison-lang.org/docs/usage-topics/workflow-how-tos/update-code/) describe propagation and a temporary branch for dependents needing manual repair. [Unison's test runner](https://www.unison-lang.org/docs/usage-topics/testing/) caches deterministic results and separates tests using I/O.

**Implication for viz-lang.** Keep a public interface fingerprint distinct from an implementation digest. A compatible body edit can preserve type information while invalidating behavioral evidence. Exclude formatting and source positions from semantic identity. Preserve source locations separately for diagnostics. If recursive groups lack a canonical representation, reject the cycle with a path. A public Rust rename can break consumers even when a private viz-lang rename preserves identity.

### Zero evolved from graph edits to verified artifacts

The article describes Vercel Labs' **v0.3.4** design. Its [graph architecture](https://github.com/vercel-labs/zerolang/blob/v0.3.4/docs/articles/concepts/graph-architecture.md) stores declarations, calls, types and source mappings. The [CLI reference](https://github.com/vercel-labs/zerolang/blob/v0.3.4/docs/articles/cli-reference.md) shows queries for references and calls, a patch precondition on the graph hash, dry runs and explicit projection import. Structural validation catches missing edges and malformed lists. The [diagnostics guide](https://github.com/vercel-labs/zerolang/blob/v0.3.4/docs/articles/diagnostics.md) exposes fix identifiers and repair plans. An accepted structural edit still needs relevant behavior checks.

The [v0.10.0 release](https://github.com/vercel-labs/zerolang/releases/tag/v0.10.0) and [artifact contract](https://github.com/vercel-labs/zerolang/blob/v0.10.0/docs/artifact-contract.md) describe a different system. The editable artifact is an executable, with separate intent, test cases and verification receipts. A stale base digest blocks publication. Earlier accepted revisions remain available.

**Implication for viz-lang.** Return the observed revision alongside a targeted query. Let a proposed edit name its subject and expected old identity. Report what was checked, which results were reused and what remains unverified. A receipt must be attributable to the checker. A patch author's assertion of success is insufficient.

### MoonBit makes compiler information easy to request

The [MoonBit Agent IDE](https://docs.moonbitlang.com/en/stable/toolchain/moonide/index.html) supports symbol lookup, position-based resolution for shadowed names, reference searches with a test marker, rename previews and package outlines. The [build tutorial](https://docs.moonbitlang.com/en/latest/toolchain/moon/tutorial.html) describes parallel and incremental builds based on [n2](https://github.com/evmar/n2). Neither feature alone establishes shared verification across machines.

**Implication for viz-lang.** An agent choosing a migration candidate needs its signature, direct dependencies, callers and attached requirements before it needs full bodies. Return deterministic ordering and a bounded result. Include a way to retrieve omitted detail. Measure bytes returned for a routine edit alongside time spent checking it.

### Verse distinguishes rollback from compatibility

Epic documents [rollback in failure contexts](https://dev.epicgames.com/documentation/fortnite/basics-of-writing-code-9-failure-and-control-flow-in-verse) and [compatibility checks on published persistent data](https://dev.epicgames.com/documentation/fortnite/using-persistable-data-in-verse). For example, a persisted struct's shape is fixed after publication, while a persisted class can gain fields with defaults. The article's [Book of Verse chapter](https://verselang.github.io/book/18_evolution/) discusses broader evolution rules, some concerning unreleased features. Epic's [UE6 roadmap](https://www.unrealengine.com/news/the-road-to-ue-6) describes distributed rollback, migration and replay as a prototype and a goal.

**Implication for viz-lang.** Compare exported interfaces against the last accepted public version. Give consumers a migration window by adding a second function for a breaking change. A transaction over program definitions cannot undo arbitrary effects performed by a Rust library.

## A publication protocol for a local swarm

1. Read one consistent snapshot. Record the definitions the agent relied on, expected names that were absent, and any requirements or policies used.
2. Resolve the proposed definitions together. Derive dependencies from the compiler. A caller-supplied dependency list can miss a newly introduced reference.
3. Check preconditions against the current revision. If the base moved, reject stale assumptions or reapply independent edits to the current state. Recompute affected dependents and requirements there, including newly added callers.
4. Check the combined candidate. Keep requirement changes separately reviewable so implementation edits cannot silently weaken the acceptance criteria.
5. Publish definitions, names, references, evidence and the new head atomically. If checking happened outside the writer transaction, verify that the checked parent is still current before publishing. Restart validation if it changed.
6. On rejection, leave the previous head readable and return the smallest actionable conflict. Include expected and observed identities for stale reads, or a counterexample for a failed requirement.

[SQLite isolation](https://sqlite.org/isolation.html) permits a simple initial implementation using `BEGIN IMMEDIATE` to serialize the read-check-write sequence. Long checks then block other writers. [Write-ahead logging](https://sqlite.org/wal.html) can improve reader concurrency but still permits only one writer and requires a shared host. Use the [backup API](https://www.sqlite.org/backup.html) for a consistent live snapshot. Cross-machine collaboration needs a separate coordination or exchange protocol.

## Where Rust changes the design

De Goes proposes keeping [TypeScript's semantics](https://www.typescriptlang.org/docs/handbook/declaration-merging.html) and [npm](https://docs.npmjs.com/about-npm/). For viz-lang the equivalent constraint is that an existing Rust crate must remain buildable while functions migrate one at a time.

Rust already demonstrates an important optimization. The [rustc incremental compilation guide](https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation-in-detail.html) describes how a query can recompute a result after an input changes, find the same answer, then spare downstream queries. Apply that distinction separately to three questions.

| Question | What must remain unchanged for reuse? |
| --- | --- |
| Does this call type-check? | The call expression, resolved bindings, interfaces, effect constraints, language rules and checker version. |
| Is this the same implementation? | A versioned, unambiguous encoding of the typed body with local positions, ordered arguments and resolved dependency digests. |
| Did this check pass under the same assumptions? | The requirement, implementation closure, fixtures, input domain, seed if any, evaluator version, settings and all other observed inputs. |

For example, raising the member discount to 60 leaves the return type intact. A caller can reuse a type result even though the discount law needs a fresh result. When an external input cannot be identified, run the relevant check again and describe what it covered.

| Boundary | Consequence for viz-lang |
| --- | --- |
| [Cargo resolution](https://doc.rust-lang.org/cargo/reference/resolver.html) | Cargo can select multiple versions, but types from different versions can be incompatible and native `links` names must remain unique. Leave resolution to Cargo. |
| [Build scripts](https://doc.rust-lang.org/cargo/reference/build-scripts.html) and [build cache](https://doc.rust-lang.org/cargo/reference/build-cache.html) | A Rust declaration's hash cannot capture environment reads, build inputs, enabled features, target or compiler. Keep external calls out of reusable deterministic results unless all relevant inputs are modeled. Distinguish Cargo's artifact reuse from evidence reuse. |
| [Rust API compatibility](https://doc.rust-lang.org/cargo/reference/semver.html) | Preserve public names, visibility and callable signatures. Compile a downstream Rust consumer against each migration step. Keep existing integration tests for behavior. |
| [Git objects](https://git-scm.com/book/en/v2/Git-Internals-Git-Objects) | Git can preserve a reviewable source projection and its history. A file hash alone cannot establish the meaning of a resolved call. Test export and reimport for semantic equivalence. |

## Experiments that distinguish these designs

- **Reuse.** Edit whitespace, then a private binding, then a leaf's behavior without changing its type. Record changed identities, checks executed and evidence reused for each step. A newly failing dependent requirement must never hit the old result.
- **Concurrency.** Run two processes against one snapshot. Try disjoint edits, two writes to the same symbol, a newly introduced dependency and the two-discount case above. Inspect the final head and any rejected proposal's diagnostics.
- **Migration.** Substitute one pure function while preserving the Rust API. Run original and replacement against the same corpus, including error cases. Repeat with a crate-backed function and record which checks require Cargo.
- **Economics.** Compare cold import, no-op edit, unrelated edit and transitive edit on the same machine and locked dependency set. Report elapsed time, compiler invocations and checks actually run. Keep external integration runs visible in the accounting.
