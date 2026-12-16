#!/usr/bin/env python3
"""Measure explicit scalar Wasm cache layers using a prebuilt viz executable."""

import argparse
import base64
from contextlib import contextmanager
import hashlib
import json
from pathlib import Path
import platform
import subprocess
import tempfile
import time

from native import ROOT, sha256, summarize
from native_session import Client, HEX64, no_tools_environment, require

NAME = "measured"
MODES = ("no_store", "empty_store", "populated_store")


def source(steps):
    terms = ["(x * 1.125 + 0.125)"] * steps
    while len(terms) > 1:
        paired = [f"({a} + {b})" for a, b in zip(terms[::2], terms[1::2])]
        terms = paired + (terms[-1:] if len(terms) % 2 else [])
    expression = terms[0]
    return (
        f"fn adjust(x:f64)->f64{{{expression}}}\n"
        f"pub fn {NAME}(x:f64)->f64{{adjust(x) + 0.5}}\n"
    )


@contextmanager
def session(binary, work, cache=None):
    args = [str(binary), "session"]
    if cache is not None:
        args.extend(["--cache-dir", str(cache)])
    started = time.perf_counter_ns()
    proc = subprocess.Popen(
        args, cwd=work, env=no_tools_environment(work),
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
    )
    spawn_ms = (time.perf_counter_ns() - started) / 1e6
    with proc:
        io = Client(proc)
        try:
            yield io, spawn_ms
            io.close()
        except BaseException:
            if proc.poll() is None:
                proc.kill()
            proc.wait()
            raise
        finally:
            io.reader.close()


def check(client, text):
    report = client.request(op="check", source=text)
    require(report["cache"]["program"] is False, "First check reused a program in a fresh session")
    return report, client.elapsed_ms


def scalar(client, program, layer, *, hit=False):
    reply = client.request(op="compile", program=program, name=NAME, target="wasm")
    elapsed = client.elapsed_ms
    cache = reply["cache"]
    require(cache.get("layer") == layer and cache["module"] is hit, "Unexpected scalar cache layer")
    require(HEX64.fullmatch(cache["key"]), "Invalid compiler cache key")
    require(reply["target"] == "wasm" and reply["name"] == NAME, "Unexpected scalar export")
    binary = base64.b64decode(reply["binary"], validate=True)
    require(binary[:8] == b"\x00asm\x01\x00\x00\x00" and len(binary) == reply["bytes"],
            "Invalid Wasm module")
    words = json.dumps(list(binary), separators=(",", ":")).encode()
    require(hashlib.sha256(words).hexdigest() == reply["module_hash"], "Wasm module hash differs")
    return (cache["key"], reply["id"], binary), elapsed


def revision_probe(binary, work, text, exact):
    cache = work / "probe-store"
    with session(binary, work, cache) as (client, _):
        checked, _ = check(client, text)
        initial, _ = scalar(client, checked["program"], "compiled")
        require(initial == exact, "Disk seed differs from the no-store module")
    unrelated = text + "fn unrelated(x:f64)->f64{x}\n"
    with session(binary, work, cache) as (client, _):
        client.request(op="compile", program=checked["program"], name=NAME, target="wasm", error="E_SESSION")
        current, _ = check(client, unrelated)
        recovered, _ = scalar(client, current["program"], "disk", hit=True)
        require(current["program"] != checked["program"] and recovered == exact,
                "Unrelated edit failed to reuse the checked closure")
    revised = text.replace("1.125", "1.25", 1)
    require(revised != text, "Missing transitive edit")
    with session(binary, work, cache) as (client, _):
        changed, _ = check(client, revised)
        candidate, _ = scalar(client, changed["program"], "compiled")
        require(all(before != after for before, after in zip(exact, candidate, strict=True)),
                "Transitive helper edit kept a stale artifact")

    with session(binary, work, cache) as (client, _):
        changed, _ = check(client, revised)
        reused, _ = scalar(client, changed["program"], "disk", hit=True)
        require(reused == candidate, "Reopened successor differs")
    return {"unrelated_edit": "disk", "changed_transitive_helper": "compiled_then_disk",
            "prior_unchecked_handle": "E_SESSION"}


def measure(binary, work, label, steps, samples):
    text = source(steps)
    plain = work / "no-store"
    plain.mkdir()
    with session(binary, plain) as (client, _):
        checked, _ = check(client, text)
        exact, _ = scalar(client, checked["program"], None)
    require(not list(plain.iterdir()), "Plain session wrote files")
    conformance = revision_probe(binary, work, text, exact)
    populated = work / "populated"
    with session(binary, work, populated) as (client, _):
        checked, _ = check(client, text)
        seeded, _ = scalar(client, checked["program"], "compiled")
        require(seeded == exact, "Wrong seed artifact")
    metrics = {mode: {} for mode in MODES}
    order = []
    for i in range(samples):
        rotation = i % len(MODES)
        modes = MODES[rotation:] + MODES[:rotation]
        order.append(modes)
        with tempfile.TemporaryDirectory(prefix="sample-", dir=work) as temp:
            empty = Path(temp) / "empty-store"
            for mode in modes:
                match mode:
                    case "no_store":
                        cache, cwd, layer = None, plain, None
                    case "empty_store":
                        cache, cwd, layer = empty, work, "compiled"
                    case "populated_store":
                        cache, cwd, layer = populated, work, "disk"
                with session(binary, cwd, cache) as (client, spawn_ms):
                    report, check_ms = check(client, text)
                    require(report["checker"] == checked["checker"], "Checker changed during run")
                    first, compile_ms = scalar(client, report["program"], layer, hit=layer == "disk")
                    second, memory_ms = scalar(client, report["program"], "memory" if cache else None, hit=True)
                    require(first == second == exact, "Compiled bytes, definition or key differ between layers")
                for metric, value in {
                    "spawn_ms": spawn_ms, "first_check_ms": check_ms, "first_compile_ms": compile_ms,
                    "repeat_memory_ms": memory_ms,
                    "spawn_check_compile_sum_ms": spawn_ms + check_ms + compile_ms,
                }.items():
                    metrics[mode].setdefault(metric, []).append(value)
            require(not list(plain.iterdir()), "Plain session wrote files")
    files = [file for file in populated.rglob("*") if file.is_file()]
    binary_key, definition, wasm = exact
    return {
        "workload": label, "expression_repetitions": steps,
        "source_sha256": hashlib.sha256(text.encode()).hexdigest(),
        "checker": checked["checker"], "definition": definition, "cache_key": binary_key,
        "wasm_bytes": len(wasm), "wasm_sha256": hashlib.sha256(wasm).hexdigest(),
        "populated_cache": {"files": len(files), "bytes": sum(file.stat().st_size for file in files)},
        "samples_per_mode": samples, "mode_order": order, "conformance": conformance,
        "results_ms": {
            mode: {name: summarize(values) for name, values in lanes.items()}
            for mode, lanes in metrics.items()
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", default=ROOT / "target/release/viz", type=Path)
    parser.add_argument("--samples", type=int, default=31)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if not 1 <= args.samples <= 501:
        parser.error("--samples must be in 1..501")
    binary = args.binary.resolve(strict=True)
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="session-cache-", dir=target) as temp:
        work = Path(temp)
        results = []
        for label, steps in [("tiny", 1), ("larger", 32)]:
            fixture = work / label
            fixture.mkdir()
            results.append(measure(binary, fixture, label, steps, args.samples))
    report = {
        "schema": "viz-lang:session-cache-bench@1", "binary_sha256": sha256(binary),
        "harness_sha256": sha256(Path(__file__)), "system": platform.system(),
        "machine": platform.machine(), "client": platform.python_version(),
        "measurement": [
            "Spawn measures Popen wall-clock latency; remaining process startup can overlap the first check.",
            "Request timings include client JSON, pipes, and complete reply parsing. Separate validation is untimed.",
            "Each mode starts a fresh process; repeat memory is the immediately following compile in that process.",
            "Empty disk store includes cache record creation in first compile. Populated disk store is preseeded.",
            "Disk means a cross-process artifact hit; the operating system page cache is uncontrolled.",
            "No Wasm engine compilation, module execution or device work in measured compile intervals.",
        ],
        "workloads": results,
    }
    text = json.dumps(report, indent=2, allow_nan=False) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text)
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
