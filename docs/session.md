# Keep a compiler open for an agent

Run `viz session` once. Send one UTF-8 JSON object per line to standard input and read its reply immediately from standard output. The process accepts another request after an error. Close the input to exit. There is no network listener, database or project publication. The normal standalone [runtime requirements](research/direct-compilation.md) apply.

## A working client

Run this Python example from a directory containing the [sample program](../bench/fixtures/standalone.viz), with the installed `viz` on PATH. Python is just the client. Each request and reply fits on a single line.

```python
import base64
import json
import subprocess
from pathlib import Path

with subprocess.Popen(["viz", "session"], stdin=subprocess.PIPE,
                      stdout=subprocess.PIPE, text=True, encoding="utf8") as viz:
    def ask(**request):
        print(json.dumps(request), file=viz.stdin, flush=True)
        line = viz.stdout.readline()
        if not line:
            raise EOFError("viz session closed before replying")
        reply = json.loads(line)
        if "error" in reply:
            raise ValueError(reply["error"])
        return reply["ok"]

    source = Path("standalone.viz").read_text(encoding="utf8")
    first = ask(op="check", source=source, canonical=True)
    program = first["program"]
    assert ask(op="run", program=program, name="scale", args=[2])["value"] == 3
    ir = ask(op="ir", program=program, name="scale")
    trace = ask(op="ir", program=program, name="scale", trace=True, args=[2])
    assert trace["values"][ir["result"]] == 3
    wasm = ask(op="compile", program=program, name="scale", target="wasm")
    Path("scale.wasm").write_bytes(base64.b64decode(wasm["binary"]))
    graph = ask(op="flow", program=program, name="profile")
    print(len(graph["rows"]), "dependencies in the flow table")
    ask(op="check", source=first["canonical"])
    updated = first["canonical"].replace("1.25", "1.5")
    second = ask(op="check", source=updated)
    assert second["definitions"]["profile"]["id"] != first["definitions"]["profile"]["id"]
    assert ask(op="run", program=program, name="scale", args=[2])["value"] == 3
    viz.stdin.close()
```

## Requests

| `op` | Other fields | Value in `ok` |
| --- | --- | --- |
| `check` | `source`, optional boolean `canonical` | `program` handle, `checker`, `definitions` with `id`, `kind` and `signature`, `proofs`, `laws`, `checked`, `reused_types` and `cache.program`. Request the canonical source to make local edits on known definition boundaries. |
| `run` | `program`, `name`, `args` array | Scalar result in `value`, definition `id` and `execution` set to `interpreter`. Contract failures retain diagnostics. |
| `compile` | `program`, `name`, `target` | For `wasm`, a direct scalar module. For `webgpu`, a launch module with `wgsl`, `abi` and a `receipt` rebuilt for this checked program or null without proof obligations. Both include `name`, `id`, `program`, `target`, base64 `binary`, `bytes`, `module_hash`, `cache.module` and `cache.key`. |
| `jit` | `program`, `name`, `backend`, numeric `args` array | [Native f64 execution](native.md) with result bits, compilation and reuse details. |
| `object` | `program`, `name`, `backend`, `target` | Relocatable [ELF object](native.md) in `object_base64`, digest and target metadata. |
| `ir` | `program`, `name`, optional `args`, `trace` or `flow` | A [scalar execution plan](#inspect-a-scalar-execution), ordered trace, result or flow table. |
| `graph` | `program`, definition `name` | The compiler's typed graph for a chart, kernel or function. |
| `flow` | `program`, chart `name`, optional node `focus` | A [directed flow table](diagrams.md) for the same graph. |
| `review_data` | `before`, `after` | [Pinned input comparison](#compare-pinned-inputs). Independent of program handles. |
| `review_arrow` | `before`, `after` | [Two pinned Arrow IPC streams](#compare-arrow-streams). Independent of program handles. |
| `fields` | `program`, chart `name` | The array of editable fields and their guards. |

Use a lossless JSON client for full-range signed integers. A GPU result describes emitted code. Device setup, dispatch, inspection and completion require a compatible host. No GPU buffers or inputs are cached by this command. Use a Wasm engine to execute an emitted scalar module. Checked failures there trap. Use `run` for the detailed diagnostic. The command accepts neither caller-supplied proof records nor requests to write project state. Use [guarded proposals](transactions.md) to publish a reviewed change.

## Identities and failure handling

- The compiler hashes the entire named program and checker. Equivalent formatting keeps the handle. A different definition gets a different program handle. An unchanged typed signature can leave a caller's type check reusable while changing the caller's semantic ID.
- Each session retains up to eight recently used, accepted programs. An unknown or evicted handle returns `E_SESSION`. Recheck the source in the current session. A failed edit neither replaces an accepted program nor evicts it. The line limit is 4 MiB including its newline, and the decoded source limit is 2 MiB. Language token, expression and dataset limits still apply.
- `cache.program` indicates an exact retained source. A single-definition edit can reuse parsing boundaries if both sources are canonical, at most 64 KiB each, and have at least two definitions. The checker re-evaluates dependencies. The native proof gate rebuilds each required obligation. Only evidence matching the obligation, checker, solver and proof model from an accepted program can be reused. Z3 is required for eligible integer kernels.
- `cache.module` records reuse of generated bytes. Changing an unrelated definition permits reuse. Export names, the full named dependency closure, checker, target and host ABI contribute to the artifact key. WebGPU keys also include the [routing policy](compiler-policy.md) and applicable reduction helpers. The cross-program cache retains up to 24 artifacts within an 8 MiB byte budget for binaries and shader text. Each checked entry also retains up to 24 scalar modules within 1 MiB and 24 GPU module results. As in the file CLI, `module_hash` is SHA-256 over the compact JSON array of unsigned bytes. These limits do not bound process RSS.
- A rejection has an `error` object containing a diagnostic code and message. Malformed objects and unknown fields return `E_REQUEST`. The session consumes a whole oversized line before returning `E_LIMIT`. Write one request and read the reply before sending a batch that could fill both pipes.

See the [measured loop](local-performance.md#persistent-compiler-session), [native rejection tests](../tests/session.rs), [standalone byte comparisons](../viz/tests/standalone.mjs) and [benchmark client](../bench/session.py).

## Reuse scalar Wasm between processes

For a trusted local directory, start `viz session --cache-dir target/agent-cache`. Each new session still needs a successful `check`. Send `compile` with `target` set to `wasm`. A reply includes `cache.layer` equal to `compiled`, `memory` or `disk`. A different process with the same directory can reuse the scalar module. With no directory option the normal in-memory behavior and reply shape stay unchanged.

The cache holds up to 64 direct-mapped records in `viz-scalar-wasm-v1`, each with up to 256 KiB of module bytes. A collision replaces a slot. Readers validate the key, checksum, Wasm structure and scalar ABI. An invalid entry is a miss. Writers use a lock and rename complete files into place. A cache write failure leaves the compiled result usable. Use a directory controlled by the same user as the compiler. A checksum can detect corruption but cannot authenticate a writer. Cached bytes can contain exported names. Keep this directory outside version control.

The store does not persist program handles, proofs, native machine code, GPU modules or device state. The optional [native generators](native.md) retain their own bounded in-process caches. Compare smaller and larger fixtures with `python3 bench/session_cache.py target/release/viz --samples 31 --out target/bench/session-cache.json`. Disk hits can cost more than compiling a tiny function. The [cache tests](../tests/session_disk.rs) include stale and malformed modules, interrupted publication and concurrent clients.

## Inspect a scalar execution

The [numeric IR](numeric-ir.md) request uses the immutable program held by the session. Send `{"op":"ir","program":"HANDLE","name":"scale"}` for the plan. Add `"flow":true` for a chart-ready edge table. Supply a numeric `args` array to evaluate the plan, or add `"trace":true` with that array for a report of executed slots. Trace reports include a failed guard as data. Evaluation reports the failure as an error. An invalid request leaves the accepted program intact.

## Compare pinned inputs

Take the original `json` string and `data_id` from each `viz studio-db` packet. Keep the inner strings intact. Parsing them as JavaScript numbers can round large integers. With the Python session helper above, pass two locally saved packets through the same session.

```python
def pinned(path):
    packet = json.loads(Path(path).read_text(encoding="utf8"))
    return {key: packet[key] for key in ("json", "data_id")}

diff = ask(op="review_data", before=pinned("before.json"), after=pinned("after.json"))
if "unavailable" in diff:
    print(diff["unavailable"])
else:
    print(diff["rows"]["changed"], diff["categories"]["keysAdded"])
```

The checker verifies the canonical input fingerprints. A mismatch returns `E_SNAPSHOT_DATA`. The report contains counts and up to eight zero-based positions per list. It excludes row values and category names. Positions refer to original input slots before table operations. Insertions and reordering can change many following slots. `changed` compares shared positions. `added` and `removed` count trailing slots. Distinct category keys are compared separately, with the first original or imported position reported for each missing or new key. A repeated category can affect slot counts without introducing a new key.

Each input is bounded to 1 MiB of UTF-8, 20,000 rows and 2,000 category slots. A larger input returns `unavailable` inside the session's request limit. The byte cap is applied before decoding. The operation compares JSON snapshots. For typed files use a [separate Arrow review](#compare-arrow-streams). A changed input identity blocks draft transfer in all cases.

## Compare Arrow streams

Each handle contains the standard base64 encoding of a complete, supported IPC **stream** and the lowercase SHA-256 of its original bytes. Use the [before](../arrow/fixtures/buoy-before.arrows) and [after](../arrow/fixtures/buoy-after.arrows) synthetic fixtures with the session helper above.

```python
import hashlib

def arrow_input(side):
    raw = Path(f"arrow/fixtures/buoy-{side}.arrows").read_bytes()
    return {"ipc": base64.b64encode(raw).decode("ascii"),
            "data_id": hashlib.sha256(raw).hexdigest()}

report = ask(op="review_arrow", before=arrow_input("before"), after=arrow_input("after"))
assert report["rows"]["added"]["count"] == 1
assert report["cells"]["values"]["count"] == 8
assert report["cells"]["missingness"]["count"] == 2
```

The Wasm API is `runtime.compiler.reviewArrow(before, after)`. The [native and Wasm implementation](../viz/src/arrow_revision.rs) checks the pinned bytes and aligns rows by absolute input position, across empty batches or changed batch boundaries. An insertion can change every later position. Additions and removals count the unmatched tail. Only transitions between present and null count as missingness changes. A row can have both kinds of change.

The ordered field names, types, nullability and field and schema metadata must agree. Boolean and UTF-8 cells compare by value. Integers and floating-point values compare by fixed-width bits, including signed zero. Null payloads, packing and padding do not affect `logical_equal`. The independent `bytes_equal` flag also detects a pure repack.

The response contains counts and up to eight zero-based row positions or `[row, column]` pairs per change type. It omits cell values, names and metadata. Each input allows at most 1 MiB decoded, 20,000 rows, 64 columns and 128 record batches. The [reader](../arrow/src/revision.rs) also bounds each IPC metadata block and the decoded schema to 32 KiB. Schema differences and exceeded review limits give `unavailable` within the outer session request limit. Malformed bytes and wrong fingerprints fail with `E_ARROW_REVISION`. The operation keeps no input handle and confers no permission to transfer a proposal to a changed dataset.
