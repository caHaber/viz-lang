#!/usr/bin/env python3
"""Reproducible native viz-lang CLI/build timing and peak-RSS benchmark."""
from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def percentile95(values):
    ordered = sorted(values)
    return ordered[max(0, __import__('math').ceil(.95 * len(ordered)) - 1)]


def summarize(values):
    return {"raw": values, "median": statistics.median(values),
            "p95": percentile95(values), "max": max(values)}


def run_measured(argv, env=None, cwd=ROOT):
    """Measure a fresh child process. Temp files prevent pipe backpressure."""
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        start = time.perf_counter_ns()
        proc = subprocess.Popen(argv, cwd=cwd, env=env, stdout=out, stderr=err)
        if hasattr(os, "wait4"):
            _, status, usage = os.wait4(proc.pid, 0)
            elapsed = (time.perf_counter_ns() - start) / 1e6
            code = os.waitstatus_to_exitcode(status)
            proc.returncode = code
            rss = int(usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024))
        else:
            code = proc.wait()
            elapsed = (time.perf_counter_ns() - start) / 1e6
            rss = None
        if code:
            err.seek(0)
            detail = err.read().decode(errors="replace")[-4000:]
            raise RuntimeError(f"command failed ({code}): {argv!r}\n{detail}")
        return elapsed, rss


def capture(argv, env=None, cwd=ROOT):
    return subprocess.run(argv, cwd=cwd, env=env, text=True,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True).stdout.strip()


def sha256(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", required=True, type=Path)
    ap.add_argument("--samples", type=int, default=5)
    ap.add_argument("--cold-build", action="store_true", help="also build in a fresh temporary Cargo target dir")
    args = ap.parse_args()
    if args.samples < 1:
        ap.error("--samples must be at least 1")

    bin_path = ROOT / "target/release/viz"
    solver = os.environ.get("VIZ_Z3") or str(ROOT / "target/solver/bin/z3")
    env = os.environ.copy()
    if Path(solver).exists():
        env["VIZ_Z3"] = str(Path(solver).resolve())
    elif shutil.which("z3"):
        env["VIZ_Z3"] = shutil.which("z3")
        solver = shutil.which("z3")

    # Required prebuild is intentionally outside measured CLI invocations.
    capture(["cargo", "build", "--locked", "--offline", "--release", "-p", "viz-lang"], env)
    if not bin_path.exists():
        raise RuntimeError(f"expected release executable at {bin_path}")

    terrain_data = ROOT / "target/bench/native-terrain.json"
    terrain_data.parent.mkdir(parents=True, exist_ok=True)
    rows = [{"x": round(-3 + col * 6 / 48, 6), "y": round(-3 + row * 6 / 48, 6)}
            for row in range(49) for col in range(49)]
    terrain_data.write_text(json.dumps(rows, separators=(",", ":")) + "\n")

    datasets = {
        "latency": ROOT / "examples/statistics/latency.json",
        "iris": ROOT / "viz/examples/iris.json",
        "terrain": terrain_data,
    }
    specs = [
        ("check.latency", ["check", "examples/statistics/latency.viz"]),
        ("emit.latency", ["emit", "examples/statistics/latency.viz"]),
        ("wasm.scalar.latency", ["wasm", "examples/statistics/latency.viz", "latency", "target/bench/native-latency.wasm"]),
        ("check.summary", ["check", "viz/examples/summary.viz"]),
        ("plot.summary.iris", ["plot", "viz/examples/summary.viz", "summary", str(datasets["iris"])]),
        ("wasm.gpu.summary", ["wasm", "viz/examples/summary.viz", "summary", "target/bench/native-summary.wasm"]),
        ("check.terrain", ["check", "viz/examples/terrain.viz"]),
        ("wgsl.terrain", ["wgsl", "viz/examples/terrain.viz", "terrain"]),
        ("gpu.terrain", ["gpu", "viz/examples/terrain.viz", "terrain", "target/bench/native-terrain.wasm"]),
        ("plot.terrain", ["plot", "viz/examples/terrain.viz", "terrain", str(terrain_data)]),
    ]
    metrics = {}
    for name, command in specs:
        times, rsses = [], []
        for _ in range(args.samples):
            elapsed, rss = run_measured([str(bin_path), *command], env)
            times.append(round(elapsed, 4))
            if rss is not None:
                rsses.append(rss)
        entry = {"unit": "ms", **summarize(times)}
        if rsses:
            entry["peak_rss_bytes"] = summarize(rsses)
        metrics["viz-lang." + name] = entry

    times, rsses = [], []
    for _ in range(args.samples):
        elapsed, rss = run_measured(["cargo", "build", "--locked", "--offline", "--release", "-p", "viz-lang"], env)
        times.append(round(elapsed, 4))
        if rss is not None:
            rsses.append(rss)
    entry = {"unit": "ms", **summarize(times)}
    if rsses:
        entry["peak_rss_bytes"] = summarize(rsses)
    metrics["cargo.build.noop"] = entry

    if args.cold_build:
        times, rsses = [], []
        for _ in range(args.samples):
            with tempfile.TemporaryDirectory(prefix="viz-lang-cargo-cold-") as temp:
                cold_env = env.copy()
                cold_env["CARGO_TARGET_DIR"] = str(Path(temp) / "target")
                elapsed, rss = run_measured(["cargo", "build", "--locked", "--offline", "--release", "-p", "viz-lang"], cold_env)
                times.append(round(elapsed, 4))
                if rss is not None:
                    rsses.append(rss)
            entry = {"unit": "ms", **summarize(times)}
            if rsses:
                entry["peak_rss_bytes"] = summarize(rsses)
            metrics["cargo.build.fresh_target"] = entry

    machine = {"os": platform.platform(), "arch": platform.machine(), "python": sys.version.split()[0],
               "rustc": capture(["rustc", "--version"], env), "cargo": capture(["cargo", "--version"], env),
               "solver": solver, "release_binary": str(bin_path), "release_binary_sha256": sha256(bin_path)}
    dataset_info = {key: {"path": str(path.relative_to(ROOT)) if path.is_relative_to(ROOT) else str(path),
                          "bytes": path.stat().st_size, "sha256": sha256(path)} for key, path in datasets.items()}
    document = {"schema_version": 1, "generated_at_utc": dt.datetime.now(dt.timezone.utc).isoformat(),
                "environment": machine, "datasets": dataset_info, "metrics": metrics,
                "notes": ["Each CLI sample is a fresh process; stdout and stderr are redirected to temporary files, and JSON output parsing is outside the timed interval.",
                          "Peak RSS is child-process ru_maxrss normalized to bytes (macOS reports bytes; Linux reports KiB). It excludes descendants and is unavailable where wait4 is unsupported.",
                          "Cold build uses a fresh temporary Cargo target directory; Cargo registry/source caches and OS filesystem caches may remain warm.",
                          "Wasm modules are emitted/validated, not executed; GPU timings do not include browser GPU execution or JIT.",
                          "Terrain input is a deterministic 49 by 49 grid spanning [-3, 3] on both axes."]}
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(document, indent=2) + "\n")
    print(f"wrote {args.out} ({len(metrics)} metrics)")


if __name__ == "__main__":
    main()
