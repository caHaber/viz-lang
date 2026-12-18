# Working on viz-lang

Start with [HANDOFF.md](HANDOFF.md) for the current build, then [ROADMAP.md](ROADMAP.md) for the goals and next acceptance tests. The repository should be enough to resume on another device without the original conversation.

## Intent

viz-lang is an independent, agent-first visualization language. Keep the executable named `viz`, source files on `.viz` and Cargo integration available through ordinary Rust dependencies. Rust implements the bootstrap compiler and remains an optional interop target.

## Direct compilation and compiler independence

- Preserve the installed workflow. A distributed `viz` and its declared runtime dependencies must check, compile and execute supported programs without the repository, generated Rust, Cargo or rustc. Test that boundary outside the source tree. Keep bootstrap builds separate from measurements of user work.
- Lower through an inspectable, common typed representation. Preserve direct scalar Wasm and validated WGSL for native and browser WebGPU. Target ARM64 and x86-64 machine code. Compare Cranelift and LLVM with the [same protocol](docs/research/direct-compilation.md) before selecting a default. Keep native JIT, AOT, interpreter, optional Rust and device paths distinguishable.
- Establish a baseline before adding a backend. Track sub-millisecond warm checks on small programs, millisecond-scale incremental compilation, first execution, throughput and memory. Record precision, rejection, diagnostics, contracts, transfer bytes and synchronization. Cache checked work by content and all relevant target identities.
- Move compiler operations progressively into checked viz-lang and retain a small, auditable runtime. A library implemented in viz-lang and a compiler able to rebuild itself are different milestones. Keep [the roadmap](ROADMAP.md), architecture page and handoff current.

## Language and runtime

- WebGPU is the only supported renderer. If the API, adapter, device or drawing surface is unavailable, or the device is lost, stop rendering and show an accessible error in the plot area. Never switch to a software drawing path, a static plot preview or a sampled replacement. Keep source, diagnostics and headless checks available. Wasm and native CPU computation, numerical references, labels on a working WebGPU view, gallery thumbnails and explicit exports have separate purposes. Test successful device drawing and unavailable-device behavior independently.
- Move visualization behavior into checked, queryable standard-library definitions as the language grows. Preserve thin Rust, Wasm and wgpu backends and keep device operations visible in compiler plans.
- Prefer semantic inspection and guarded proposals to text edits when operating on a checked program. Separate implementation changes from changes to requirements. Exercise both positive and deliberately rejected transactions.
- For resident charts, preserve device buffers across filtering, transforms, reductions, layout, brushing and redraw. Account separately for ingestion, upload, automatic readback, inspection, exports and queue completion. Expose computation placement and precision loss.
- A solver proof, a runtime guard, an executable example and a benchmark support different claims. Report exactly what was checked. Keep open data provenance, units, frames, assumptions and synthetic-data labels visible.
- Treat [interaction, annotations and animation](ROADMAP.md#7-make-interaction-annotation-and-animation-part-of-the-language) as checked language features. Preserve selection identity, accessible keyboard and touch controls, reduced motion and explicit transfer accounting.
- Follow the selected chart-block syntax, typed columns, explicit missing policy, table verbs and Coastal visual direction. Keep interactions workable with pointer, keyboard and touch. Use compiler field descriptors when editing charts in Studio.

## Workflows

- The Rust workspace is the compiler and native toolchain. The checked standard library lives in `compiler/std`. Browser host code is in `viz/web`. Generated Pages files in `docs` come from `npm --prefix viz run site`. Edit the source, regenerate and check the built site.
- The site's Learn and Reference pages are the source-of-truth documentation. A change to the language, its standard library, the `viz` command or the JavaScript and Wasm interfaces updates `viz/site/learn` and `viz/site/reference` in the same change, regenerates the pages and passes `node viz/tests/api-reference.mjs` and `node viz/tests/tutorial.mjs`.
- Use a fresh database under `target/` for CLI experiments. Keep personal stores, raw logs, secrets, machine paths, dependency caches and build products outside Git. Public demos intentionally include their compiler and example assets.
- Start with focused tests. Run the affected native, Wasm, browser or GPU checks from the handoff before describing a change as verified. For hot paths, compare measurements on the same machine and explain any changed workload.
- Independent agents can use separate file scopes, with a single integration pass for generated outputs. Use smaller models for bounded work when available. Keep the handoff accurate when project commands, guarantees or priorities change.
