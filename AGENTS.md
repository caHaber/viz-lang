# Working on viz-lang

Start with [HANDOFF.md](HANDOFF.md) for the current build, then [ROADMAP.md](ROADMAP.md) for the goals and next acceptance tests. The repository should be enough to resume on another device without the original conversation.

## Intent

viz-lang is an agent-first visualization language that works inside Rust projects. The typed chart and compute graph are the abstraction over Wasm and WebGPU. Keep source files on `.viz`, Cargo projects on ordinary Rust dependencies and the executable named `viz`.

- Move visualization behavior into checked, queryable standard-library definitions as the language grows. Preserve thin Rust, Wasm and wgpu backends and keep device operations visible in compiler plans.
- Prefer semantic inspection and guarded proposals to text edits when operating on a checked program. Separate implementation changes from changes to requirements. Exercise both positive and deliberately rejected transactions.
- For resident charts, preserve device buffers across filtering, transforms, reductions, layout, brushing and redraw. Account separately for ingestion, upload, automatic readback, inspection, exports and queue completion. Expose fallbacks and precision loss.
- A solver proof, a runtime guard, an executable example and a benchmark support different claims. Report exactly what was checked. Keep open data provenance, units, frames, assumptions and synthetic-data labels visible.
- Follow the selected chart-block syntax, typed columns, explicit missing policy, table verbs and Coastal visual direction. Keep interactions workable with pointer, keyboard and touch. Use compiler field descriptors when editing charts in Studio.

## Workflows

- The Rust workspace is the compiler and native toolchain. The checked standard library lives in `compiler/std`. Browser host code is in `viz/web`. Generated Pages files in `docs` come from `npm --prefix viz run site`. Edit the source, regenerate and check the built site.
- Use a fresh database under `target/` for CLI experiments. Keep personal stores, raw logs, secrets, machine paths, dependency caches and build products outside Git. Public demos intentionally include their compiler and example assets.
- Start with focused tests. Run the affected native, Wasm, browser or GPU checks from the handoff before describing a change as verified. For hot paths, compare measurements on the same machine and explain any changed workload.
- Independent agents can use separate file scopes, with a single integration pass for generated outputs. Use smaller models for bounded work when available. Keep the handoff accurate when project commands, guarantees or priorities change.
