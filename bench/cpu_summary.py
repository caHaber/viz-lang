#!/usr/bin/env python3
"""Reduce a local CPU lab report to the numerical evidence used in Architecture."""

import argparse
import json
from pathlib import Path
import re

from cpu_lab import (BACKENDS, BATCH, CASES_SHA256, NAMES, SOURCE_SHA256, TRIPLES, WARMUPS,
                     batch_report, checked_lab_reply, read_fixtures, reference_checksum, require)
from native import summarize


def stats(ns):
    samples = list(ns)
    require(samples and all(type(x) is int and x > 0 for x in samples), "invalid timing")
    result = summarize(samples)
    return {"p50": result["median"], "p95": result["p95"]}


def digest(value):
    require(isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value), "invalid digest")
    return value


def summary(report):
    require(report["schema"] == "viz-lang:cpu-native-comparison@1", "wrong CPU lab schema")
    host = report["environment"]["host_triple"]
    require(host in TRIPLES.values(), "unknown CPU target")
    spec = report["workload"]
    rounds, samples, compiles = (spec[k] for k in ("rounds", "samples_per_run", "compiles_per_run"))
    require(all(type(n) is int and 1 <= n <= limit
                for n, limit in ((rounds, 20), (samples, 10000), (compiles, 10000))),
            "invalid sample count")
    require(spec["batch"] == BATCH and spec["warmups"] == WARMUPS, "wrong batch shape")
    inputs = report["inputs"]
    _, _, artifacts = read_fixtures()
    for key, pinned in (("source_sha256", SOURCE_SHA256), ("cases_sha256", CASES_SHA256),
                        ("artifacts_manifest_sha256", artifacts)):
        require(inputs[key] == pinned, "different frozen workload")
    keys = ("source", "cases", "artifacts_manifest", "cpu_lab", "cargo_lock", "harness", "control", "runner")
    public = {
        "schema": "viz-lang:cpu-summary@1",
        "target": host,
        "hashes": {key: digest(inputs[key + "_sha256"]) for key in keys},
        "rounds": rounds, "batch": BATCH, "warmups": WARMUPS,
        "compiles": compiles, "samples": samples,
        "kernels": {},
    }
    by_key = {}
    for run in [*report["runs"], *report["c_controls"]]:
        ident = run["name"], run["backend"], run["round"]
        require(ident not in by_key, "duplicate measurement")
        by_key[ident] = run
    require(len(by_key) == len(NAMES) * (len(BACKENDS) + 1) * rounds, "wrong run count")
    for name in NAMES:
        checksum = reference_checksum(name)
        metrics = public["kernels"][name] = {}
        for backend in (*BACKENDS, "c"):
            lanes = [by_key.get((name, backend, i)) for i in range(1, rounds + 1)]
            require(all(lanes), "missing measurement")
            result = metrics[backend] = {}
            for mode in (("aot",) if backend == "c" else ("jit", "aot")):
                batches = [batch_report(r[mode], name, samples, checksum, jit=mode == "jit") for r in lanes]
                result[mode + "_batch_ns"] = stats(t for b in batches for t in b["samples_ns"])
                result[mode + "_first_call_ns"] = stats(b["first_call_ns"] for b in batches)
            if backend == "c":
                continue
            result["link_ns"] = stats(r["aot"]["link"]["wall_ns"] for r in lanes)
            peaks = [r["jit"]["memory_after"]["peak_kib"] for r in lanes]
            require(all(type(v) is int and v > 0 for v in peaks), "missing JIT high-water mark")
            result["jit_peak_bytes"] = max(peaks) * 1024
            result["objects"] = {}
            for triple in TRIPLES.values():
                objects = [r["objects"][triple] for r in lanes]
                require(all(obj["target"] == triple and obj["executed_on_host"] is (triple == host)
                            and obj["export"] == "viz_entry" and type(obj["bytes"]) is int and obj["bytes"] > 0
                            and obj["checker"] == lanes[0]["jit"]["checker"]
                            and obj["definition"] == lanes[0]["jit"]["definition"]
                            for obj in objects), "wrong object target or identity")
                require(len({(digest(obj["sha256"]), obj["bytes"]) for obj in objects}) == 1,
                        "object varies between rounds")
                result["objects"][triple] = objects[0]["bytes"]
            for label, action, runs in (
                ("jit", "bench", [r["jit"] for r in lanes]),
                ("object", "object", [r["objects"][host] for r in lanes]),
            ):
                identity = []
                for run in runs:
                    checked = checked_lab_reply(run, backend, action, name, host, compiles)
                    require(public.setdefault("checker", checked["checker"]) == checked["checker"],
                            "different compiler identities")
                    identity.append(checked["definition"])
                require(len(set(identity)) == 1 and metrics.setdefault("definition", identity[0]) == identity[0],
                        "different definition identities")
                result[label + "_first_ns"] = stats(r["first_compile"]["total_ns"] for r in runs)
                result[label + "_repeat_ns"] = stats(t["total_ns"] for r in runs for t in r["repeated"])
    return public


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    evidence = summary(json.loads(args.input.read_text()))
    args.out.write_text(json.dumps(evidence, indent=2, allow_nan=False) + "\n")
