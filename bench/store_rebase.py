#!/usr/bin/env python3
"""Pair warm native CLI previews and rebases on identical SQLite inputs."""
from __future__ import annotations

import argparse
import hashlib
import json
import math
from pathlib import Path
import shutil
import sqlite3
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "target/bench/store-rebase"
SCENARIOS = [
    ("head_preview", "preview", 4, "warm", None),
    ("rebased_preview", "preview", 3, "warm", None),
    ("rebased_apply", "apply", 3, "warm", 5),
    ("stale_conflict", "apply", 2, "conflict", "E_STALE"),
]
TABLES = {
    "revision": "rev,base,kind,reason,checker",
    "binding": "*",
    "object": "*",
    "evidence": "*",
    "revision_evidence": "*",
    "projection_cost": "*",
    "target_cache": "*",
    "architecture_policy": "*",
    "visual_rule": "*",
    "comparison_fixture": "*",
}


def chart(index, variant="original"):
    return (
        f'pub chart fleet{index:03}(x:f64,y:f64) {{ title "{variant} {index}"; '
        'missing reject; line(x,y); }'
    )


def encode(value):
    return json.dumps(value, separators=(",", ":"))


def command(binary, db, action, request):
    started = time.perf_counter_ns()
    result = subprocess.run(
        [binary, "--db", db, action, "-"],
        input=request, text=True, capture_output=True, check=False, timeout=120,
    )
    elapsed = (time.perf_counter_ns() - started) / 1_000_000
    return result, elapsed


def checked(binary, db, action, payload, revision):
    result, _ = command(binary, db, action, payload)
    if result.returncode:
        raise RuntimeError(result.stderr)
    assert json.loads(result.stdout)["committed"] == revision


def seed(binary, db, size):
    checked(binary, db, "init", "\n".join(chart(i) for i in range(size)), 1)
    for revision, (index, variant) in enumerate([(0, "warm"), (0, "original"), (1, "peer")], 2):
        checked(binary, db, "apply", encode({"base": revision - 1, "put": chart(index, variant)}), revision)


def checksum(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def states(db):
    with sqlite3.connect(f"file:{db}?mode=ro", uri=True) as connection:
        result = {}
        for table, columns in TABLES.items():
            rows = connection.execute(f"SELECT {columns} FROM {table} ORDER BY 1, 2").fetchall()
            result[table] = hashlib.sha256(repr(rows).encode()).hexdigest()
        return result


def summary(samples):
    ordered = sorted(samples)
    return {
        "p50_ms": ordered[math.ceil(len(ordered) * .50) - 1],
        "p95_ms": ordered[math.ceil(len(ordered) * .95) - 1],
        "raw_ms": samples,
    }


def temperature():
    try:
        return int(Path("/sys/class/thermal/thermal_zone0/temp").read_text()) / 1000
    except (OSError, ValueError):
        return None


def exercise(binaries, original, directory, size, pairs, warmups):
    entire = {}
    original_bytes = checksum(original)
    for name, action, base, variant, expected in SCENARIOS:
        request = encode({"base": base, "put": chart(0, variant)})
        samples = [[], []]
        for i in range(warmups + pairs):
            results = [None, None]
            after_states = [None, None]
            for lane in (i % 2, 1 - i % 2):
                db = directory / f"{name}-{lane}.sqlite"
                shutil.copyfile(original, db)
                process, elapsed = command(binaries[lane], db, action, request)
                if expected == "E_STALE":
                    assert process.returncode != 0 and not process.stdout, process.stdout
                    result = json.loads(process.stderr)
                    assert result["code"] == expected
                else:
                    assert process.returncode == 0, process.stderr
                    result = json.loads(process.stdout)
                    assert result["head_before"] == 4 and result["committed"] == expected
                    assert result["targets"]["built"] == []
                    assert len(result["targets"]["reused"]) == result["reused_types"] == size
                results[lane] = result
                if expected == 5:
                    after_states[lane] = states(db)
                else:
                    assert checksum(db) == original_bytes, "preview/rejection changed the original store"
                if i >= warmups:
                    samples[lane].append(elapsed)
            assert results[0] == results[1], f"receipt or diagnostic changed for {name}"
            assert after_states[0] == after_states[1], f"published state changed for {name}"
        entire[name] = {
            "baseline": summary(samples[0]),
            "candidate": summary(samples[1]),
            "paired_delta": summary([a - b for a, b in zip(samples[1], samples[0], strict=True)]),
        }
    return entire


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path, nargs="?")
    parser.add_argument("--sizes", nargs="+", type=int, default=[32, 128])
    parser.add_argument("--pairs", type=int, default=15)
    parser.add_argument("--warmups", type=int, default=2)
    parser.add_argument("--prepare-only", action="store_true")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if not all(2 <= size <= 256 for size in args.sizes) or args.pairs < 1 or args.warmups < 0:
        parser.error("use 2–256 definitions, positive pairs and nonnegative warmups")
    if not args.prepare_only and args.candidate is None:
        parser.error("specify both executables for timing")
    baseline = args.baseline.resolve()
    WORK.mkdir(parents=True, exist_ok=True)
    namespace = WORK / checksum(baseline)[:16]
    namespace.mkdir(exist_ok=True)
    seeds = {}
    for size in args.sizes:
        db = namespace / f"seed-{size}.sqlite"
        if not db.exists():
            with tempfile.TemporaryDirectory(dir=namespace) as tmp:
                pending = Path(tmp) / "setup.sqlite"
                seed(baseline, pending, size)
                pending.rename(db)
        seeds[size] = db
    if args.prepare_only:
        return
    binaries = [baseline, args.candidate.resolve()]
    thermal = [temperature(), None]
    output = {
        "method": "whole CLI wall time on copies of the same warm store; setup and parity checks excluded",
        "binary_sha256": [checksum(binary) for binary in binaries],
        "pairs": args.pairs,
        "warmups": args.warmups,
        "results": {},
    }
    with tempfile.TemporaryDirectory(dir=namespace) as tmp:
        for size, seed_db in seeds.items():
            output["results"][size] = exercise(binaries, seed_db, Path(tmp), size, args.pairs, args.warmups)
    thermal[1] = temperature()
    output["temperature_c"] = thermal
    text = json.dumps(output, indent=2) + "\n"
    if args.out:
        args.out.write_text(text)
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
