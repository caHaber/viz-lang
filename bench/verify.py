#!/usr/bin/env python3
"""Run the repeatable viz-lang performance verification suite."""
from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from native import ROOT, run_measured, capture, sha256


def invoke(argv, env=None, measured=False):
    if measured:
        elapsed, rss = run_measured(argv, env)
        return elapsed, rss, ""
    p = subprocess.run(argv, cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE,
                       stderr=subprocess.PIPE)
    if p.returncode:
        raise RuntimeError(f"command failed ({p.returncode}): {' '.join(map(str, argv))}\nstdout:\n{p.stdout[-3000:]}\nstderr:\n{p.stderr[-3000:]}")
    return p.stdout


def run_gated_tests(cpu_only):
    solver = os.environ.get("VIZ_Z3") or str(ROOT / "target/solver/bin/z3")
    if not Path(solver).exists() and shutil.which("z3"):
        solver = shutil.which("z3")
    env = os.environ.copy()
    if Path(solver).exists():
        env["VIZ_Z3"] = str(Path(solver).resolve())
    checks = [["cargo", "test", "--workspace", "--locked", "--offline"]]
    if not cpu_only:
        checks.append(["cargo", "test", "--locked", "--offline", "-p", "viz-gpu", "--", "--include-ignored"])
    if not cpu_only:
        checks.append(["npm", "--prefix", "viz", "test"])
    for cmd in checks:
        print("verify:", " ".join(cmd), flush=True)
        invoke(cmd, env)


def metric_samples(doc):
    """Return metric entries, accepting suite JSON and direct metrics JSON."""
    return doc.get("metrics", doc)


def headless_document(doc, wasm_path):
    """Adapt the warm in-process/headless CLI JSON to suite metric shape."""
    metrics = {}
    for name, value in doc["metrics"].items():
        metrics["browser.headless." + name] = {
            "unit": "ms", "median": value["median_ms"], "p95": value["p95_ms"],
            "raw": value["raw_ms"], "n": value["n"],
        }
    return {
        "environment": {"headless_node": doc["node"], "compiler_wasm_sha256": sha256(wasm_path)},
        "datasets": {"headless_definitions": doc["defs"]},
        "metrics": metrics,
        "notes": ["Headless warm compiler timings run in one persistent Wasm instance; CLI timings spawn a fresh process.",
                  f"Headless compiler fixture contains {doc['defs']} definitions; proved: {', '.join(doc['proofs']) or 'none'}."],
    }


def comparable(baseline, current):
    # Paths and compiler binary hashes are intentionally excluded; source changes are measured.
    ignored = {"release_binary", "release_binary_sha256", "compiler_wasm_sha256"}
    a = {k: v for k, v in baseline.get("environment", {}).items() if k not in ignored}
    b = {k: v for k, v in current.get("environment", {}).items() if k not in ignored}
    mismatches = [k for k in sorted(set(a) | set(b)) if a.get(k) != b.get(k)]
    if baseline.get("datasets", {}) != current.get("datasets", {}):
        mismatches.append("datasets")
    return not mismatches, mismatches


def make_deltas(current, baseline):
    ok, mismatches = comparable(baseline, current)
    cm, bm = metric_samples(current), metric_samples(baseline)
    result = {"comparable": ok, "mismatches": mismatches, "metrics": {}, "missing_in_baseline": [], "missing_in_current": []}
    for name in sorted(set(cm) | set(bm)):
        if name not in cm:
            result["missing_in_current"].append(name)
            continue
        if name not in bm:
            result["missing_in_baseline"].append(name)
            continue
        now, before = cm[name], bm[name]
        if now.get("unit") != before.get("unit"):
            result["metrics"][name] = {"status": "unit_mismatch", "current_unit": now.get("unit"), "baseline_unit": before.get("unit")}
            continue
        if not ok:
            result["metrics"][name] = {"status": "environment_mismatch"}
            continue
        for key in ("median", "p95"):
            x, y = now.get(key), before.get(key)
            if isinstance(x, (int, float)) and isinstance(y, (int, float)):
                if y:
                    result["metrics"].setdefault(name, {})[key + "_delta_percent"] = (x / y - 1) * 100
                elif x != y:
                    result["metrics"].setdefault(name, {})[key + "_zero_baseline_changed"] = True
        # Native process RSS is nested beside timing samples and has its own bytes unit.
        nr, br = now.get("peak_rss_bytes", {}), before.get("peak_rss_bytes", {})
        if nr or br:
            if not nr or not br:
                result["metrics"].setdefault(name, {})["status"] = "missing_peak_rss_bytes"
            else:
                for key in ("median", "p95"):
                    x, y = nr.get(key), br.get(key)
                    if isinstance(x, (int, float)) and isinstance(y, (int, float)) and y:
                        result["metrics"].setdefault(name, {})["peak_rss_bytes_" + key + "_delta_percent"] = (x / y - 1) * 100
    return result


def markdown(doc):
    lines = ["# Performance verification", "", f"Generated: {doc['generated_at_utc']}", "",
             "| Metric | Unit | Median | P95 | Peak RSS median |", "|---|---:|---:|---:|---:|"]
    for name, m in sorted(doc.get("metrics", {}).items()):
        rss = m.get("peak_rss_bytes", {}).get("median", "—")
        lines.append(f"| `{name}` | {m.get('unit','')} | {m.get('median','—')} | {m.get('p95','—')} | {rss} |")
    d = doc.get("comparison")
    if d:
        lines += ["", f"Baseline comparable: **{d['comparable']}**" + (f" (mismatches: {', '.join(d['mismatches'])})" if d["mismatches"] else ""), "",
                  "| Metric | Median Δ | P95 Δ | RSS Δ |", "|---|---:|---:|---:|"]
        for name, vals in sorted(d["metrics"].items()):
            lines.append(f"| `{name}` | {vals.get('median_delta_percent','—')}% | {vals.get('p95_delta_percent','—')}% | {vals.get('peak_rss_bytes_delta_percent','—')}% |")
        if d["missing_in_baseline"]: lines += ["", "Missing in baseline: " + ", ".join(d["missing_in_baseline"])]
        if d["missing_in_current"]: lines += ["", "Missing in current: " + ", ".join(d["missing_in_current"])]
    return "\n".join(lines) + "\n"


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--quick", action="store_true", help="use three samples")
    ap.add_argument("--samples", type=int, default=5)
    ap.add_argument("--cold-build", action="store_true")
    ap.add_argument("--save", type=Path, help="write report to PATH (default target/bench/report.json)")
    ap.add_argument("--baseline", type=Path)
    ap.add_argument("--fail-over-percent", type=float)
    ap.add_argument("--cpu-only", action="store_true", help="run native compiler/build benchmarks only; skip browser and GPU work")
    ap.add_argument("--no-tests", action="store_true", help="skip correctness gates")
    args = ap.parse_args()
    samples = 3 if args.quick else args.samples
    if samples < 1: ap.error("--samples must be at least 1")
    if args.fail_over_percent is not None and args.baseline is None: ap.error("--fail-over-percent requires --baseline")
    if not args.no_tests: run_gated_tests(args.cpu_only)

    out = ROOT / "target/bench/report.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    docs = []
    native_path = out.parent / "native.json"
    invoke([sys.executable, str(ROOT / "bench/native.py"), "--out", str(native_path), "--samples", str(samples), *(["--cold-build"] if args.cold_build else [])])
    docs.append(json.loads(native_path.read_text()))
    if not args.cpu_only:
        browser_path = out.parent / "browser.json"
        invoke(["node", "viz/build.mjs"])
        invoke(["node", "viz/tests/benchmark.mjs", "--samples", str(samples), "--out", str(browser_path)])
        docs.append(json.loads(browser_path.read_text()))
        headless_path = out.parent / "headless.json"
        headless_env = os.environ.copy()
        solver = os.environ.get("VIZ_Z3") or str(ROOT / "target/solver/bin/z3")
        if Path(solver).exists():
            headless_env["VIZ_Z3"] = str(Path(solver).resolve())
        elif shutil.which("z3"):
            headless_env["VIZ_Z3"] = shutil.which("z3")
        # The suite's own builds and browser run have just loaded the machine,
        # so headless.mjs would refuse to start; it records the load it saw.
        headless_env["VIZ_BENCH_ALLOW_BUSY"] = "1"
        invoke(["node", "bench/headless.mjs", str(samples)], headless_env)
        headless_doc = json.loads(headless_path.read_text()) if headless_path.exists() else None
        if headless_doc is None:
            raise RuntimeError("headless benchmark did not write target/bench/headless.json")
        docs.append(headless_document(headless_doc, ROOT / "target/viz/viz.wasm"))
        invoke(["cargo", "build", "--release", "--locked", "--offline", "-p", "viz-lang", "--example", "bench_gpu"])
        gpu_bin = ROOT / "target/release/examples/bench_gpu"
        elapsed, rss, stdout = run_measured_capture([str(gpu_bin), "--samples", str(samples)])
        try: gpu_doc = json.loads(stdout)
        except ValueError as e: raise RuntimeError(f"GPU benchmark did not emit JSON: {e}\n{stdout[-1000:]}")
        gpu_doc.setdefault("metrics", {})
        if rss is not None:
            gpu_doc["metrics"]["native.benchmark_process_peak_rss_bytes"] = {"unit": "bytes", "raw": [rss], "median": rss, "p95": rss, "max": rss}
        gpu_doc.setdefault("notes", []).append(f"Hot benchmark binary elapsed: {elapsed:.3f} ms; process RSS excludes GPU VRAM.")
        docs.append(gpu_doc)

    metrics, datasets, env = {}, {}, {}
    for doc in docs:
        metrics.update(metric_samples(doc))
        datasets.update(doc.get("datasets", {}))
        env.update(doc.get("environment", {}))
    browser_fixtures = [ROOT / "viz/examples/terrain.viz", ROOT / "arrow/fixtures/iris.arrows",
                        ROOT / "arrow/fixtures/terrain.arrows", ROOT / "examples/statistics/latency.viz"]
    if not args.cpu_only:
        datasets["browser_fixture_sha256"] = {str(p.relative_to(ROOT)): sha256(p) for p in browser_fixtures}
    env.update({"os": platform.platform(), "arch": platform.machine(), "python": sys.version.split()[0]})
    if shutil.which("node"):
        env["node"] = capture(["node", "--version"])
    solver = os.environ.get("VIZ_Z3") or str(ROOT / "target/solver/bin/z3")
    solver = solver if Path(solver).exists() else shutil.which("z3")
    if solver:
        try: env["solver"] = capture([solver, "--version"])
        except Exception: env["solver"] = "version unavailable"
    report = {"schema_version": 1, "generated_at_utc": dt.datetime.now(dt.timezone.utc).isoformat(), "environment": env,
              "datasets": datasets, "metrics": metrics, "notes": sum((d.get("notes", []) for d in docs), [])}
    if args.baseline:
        baseline = json.loads(args.baseline.read_text())
        report["comparison"] = make_deltas(report, baseline)
    dest = args.save or out
    dest.parent.mkdir(parents=True, exist_ok=True)
    payload = json.dumps(report, indent=2) + "\n"
    dest.write_text(payload)
    dest.with_suffix(".md").write_text(markdown(report))
    if dest != out:
        out.write_text(payload)
        out.with_suffix(".md").write_text(markdown(report))
    print(f"report: {dest} (also target/bench/report.json and .md)")
    for name, m in sorted(metrics.items()):
        delta = report.get("comparison", {}).get("metrics", {}).get(name, {})
        suffix = f" Δmedian={delta.get('median_delta_percent', 'n/a')}%" if args.baseline else ""
        rss = m.get("peak_rss_bytes", {}).get("median")
        rss_text = f" peak_rss_median={rss} bytes" if rss is not None else ""
        if args.baseline and "peak_rss_bytes_median_delta_percent" in delta:
            rss_text += f" Δpeak_rss={delta['peak_rss_bytes_median_delta_percent']}%"
        print(f"{name}: median={m.get('median','n/a')} {m.get('unit','')} p95={m.get('p95','n/a')}{rss_text}{suffix}")
    if args.fail_over_percent is not None:
        deltas = report["comparison"]
        if not deltas["comparable"]: raise RuntimeError("baseline environment/datasets differ: " + ", ".join(deltas["mismatches"]))
        if deltas["missing_in_baseline"] or deltas["missing_in_current"]:
            raise RuntimeError("baseline comparison has missing metrics: " + ", ".join(deltas["missing_in_baseline"] + deltas["missing_in_current"]))
        unit_mismatch = [name for name, v in deltas["metrics"].items() if v.get("status") in ("unit_mismatch", "missing_peak_rss_bytes")]
        if unit_mismatch: raise RuntimeError("baseline comparison has incompatible metrics: " + ", ".join(unit_mismatch))
        regressions = [(n, k) for n, vals in deltas["metrics"].items() for k, v in vals.items() if k.endswith("_delta_percent") and v > args.fail_over_percent]
        regressions += [(n, k) for n, vals in deltas["metrics"].items() for k, v in vals.items() if k.endswith("_zero_baseline_changed") and v]
        if regressions: raise SystemExit("qualified regressions over threshold: " + ", ".join(f"{n}.{k}" for n,k in regressions))


def run_measured_capture(argv):
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        start = __import__('time').perf_counter_ns()
        p = subprocess.Popen(argv, cwd=ROOT, stdout=out, stderr=err)
        if hasattr(os, "wait4"):
            _, status, usage = os.wait4(p.pid, 0)
            code = os.waitstatus_to_exitcode(status)
            rss = int(usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024))
        else:
            code, rss = p.wait(), None
        elapsed = (__import__('time').perf_counter_ns() - start) / 1e6
        if code:
            out.seek(0); err.seek(0)
            raise RuntimeError(f"GPU benchmark failed ({code})\nstdout:\n{out.read().decode(errors='replace')[-3000:]}\nstderr:\n{err.read().decode(errors='replace')[-3000:]}")
        out.seek(0)
        return elapsed, rss, out.read().decode()


if __name__ == "__main__": main()
