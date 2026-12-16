#!/usr/bin/env python3
"""Pair two frozen release bench_linked executables on native Vulkan V3D.

Build examples/bench_linked.rs from identical driver source and Cargo.lock in
separate source and Cargo target directories. Supply BEFORE and AFTER executables.
Cold setup and explicit inspections are present in each raw report and excluded
from the warm timing distributions.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import platform
import subprocess
import sys

ROWS = (64, 65_536, 1_048_576)
BRUSHES = [[0.25, 0.25, 0.75, 0.75], [0.0, 0.0, 0.5, 0.25]]


class Incomparable(ValueError):
    pass


def digest(path):
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def require(condition, reason):
    if not condition:
        raise Incomparable(reason)


def run(binary, label, rows, samples):
    try:
        completed = subprocess.run(
            [binary, str(rows), str(samples)],
            check=False, capture_output=True, timeout=300,
        )
    except (OSError, subprocess.SubprocessError) as error:
        raise Incomparable(f"{label} benchmark could not complete for {rows} rows") from error
    require(completed.returncode == 0, f"{label} benchmark refused {rows} rows")
    result = json.loads(completed.stdout)
    require(result["format"] == "viz-lang:linked-benchmark@2", "driver protocol differs")
    require(result["synthetic_input"]["rows"] == rows, "workload row count differs")
    require(result["synthetic_input"]["columns"] == 3, "workload column count differs")
    require(result["synthetic_input"]["bytes"] == rows * 12, "workload input size differs")
    require(result["brushes"] == BRUSHES, "brush workload differs")
    require(result["histogram_bins"] == 32, "histogram shape differs")
    require(result["viewport"] == [768, 512], "viewport differs")
    require(result["warm_up_brush_updates"] >= 2, "missing brush pipeline warm-up")
    require(result["automatic_readback_bytes"] == 0, "automatic readbacks in timing lane")
    adapter = result["adapter"]
    require("V3D" in adapter["name"] and adapter["backend"] == "Vulkan", "expected native Vulkan V3D")
    times = result["brush_redraw_queue_complete_ms"]
    require(len(times) == samples and all(math.isfinite(n) and n >= 0 for n in times),
            "timing lane has missing or invalid samples")
    inspection = result["inspection"]
    require(inspection["projection_bytes"] == rows * 16, "partial projection inspection")
    require(len(inspection["brushes"]) == len(BRUSHES), "missing brush inspection")
    for expected, observed in zip(BRUSHES, inspection["brushes"]):
        require(observed["brush"] == expected, "inspected brush differs from measured workload")
        require(observed["histogram_bytes"] == 272 and len(observed["histogram"]) == 68,
                "partial histogram inspection")
        require(observed["histogram"][0] == rows, "full population differs")
        require(observed["rgba_bytes"] == 768 * 512 * 4, "partial image inspection")
    return result


def invariant(result):
    inspection = result["inspection"]
    return {
        "input": result["synthetic_input"],
        "adapter": result["adapter"],
        "project_wgsl": result["fingerprints"]["project_wgsl"],
        "projection": inspection["projection_sha256"],
        "histograms": [view["histogram"] for view in inspection["brushes"]],
        "rgba": [view["rgba_sha256"] for view in inspection["brushes"]],
    }


def stats(values):
    ordered = sorted(values)
    quantile = lambda p: ordered[math.ceil(len(ordered) * p) - 1]
    return {"count": len(ordered), "p50_ms": quantile(.5), "p95_ms": quantile(.95)}


def compare(before, after, rows, samples, pairs):
    binaries = {"before": before.resolve(), "after": after.resolve()}
    fingerprints = {label: digest(path) for label, path in binaries.items()}
    require(fingerprints["before"] != fingerprints["after"], "executables are byte-identical")
    scenarios = []
    for size in rows:
        runs = []
        observed = {}
        parity = None
        for pair in range(pairs):
            order = ["before", "after"] if pair % 2 == 0 else ["after", "before"]
            results = {}
            for label in order:
                result = run(binaries[label], label, size, samples)
                actual = invariant(result)
                if parity is None:
                    parity = actual
                for fact, expected in parity.items():
                    require(actual[fact] == expected, f"{size} rows: unmatched {fact}")
                shader = result["fingerprints"]
                observed.setdefault(label, shader)
                require(observed[label] == shader, f"{size} rows: {label} fingerprints changed between runs")
                results[label] = result
            runs.append({"order": order, "reports": results})
        require(observed["before"]["linked_wgsl"] != observed["after"]["linked_wgsl"],
                "linked shader did not change")
        require(observed["before"]["bounds_wgsl"] != observed["after"]["bounds_wgsl"],
                "bounds shader did not change")
        measurements = {
            label: stats([n for pair in runs for n in pair["reports"][label]["brush_redraw_queue_complete_ms"]])
            for label in binaries
        }
        scenarios.append({"rows": size, "parity": parity, "measurements": measurements, "runs": runs})
    return {
        "format": "viz-lang:linked-normalization-pair@1",
        "status": "comparable",
        "scope": "matched frozen builds with full projection, counter and RGBA parity",
        "machine": {"os": platform.system(), "arch": platform.machine()},
        "executables_sha256": fingerprints, "scenarios": scenarios,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("--samples", type=int, default=12)
    parser.add_argument("--pairs", type=int, default=2, help="process pairs per size, alternating AB/BA")
    parser.add_argument("--rows", type=int, choices=ROWS, nargs="+", default=ROWS)
    args = parser.parse_args()
    if not 2 <= args.samples <= 100 or not 2 <= args.pairs <= 10:
        parser.error("choose 2..100 samples and 2..10 process pairs")
    try:
        report = compare(args.before, args.after, args.rows, args.samples, args.pairs)
    except (OSError, ValueError, TypeError, KeyError) as error:
        reason = str(error) if isinstance(error, Incomparable) else "missing or malformed benchmark input"
        json.dump({"status": "non_comparable", "reason": reason}, sys.stdout)
        print()
        return 1
    json.dump(report, sys.stdout, indent=2)
    print()
    return 0


if __name__ == "__main__":
    sys.exit(main())
