#!/usr/bin/env python3
"""Compare prebuilt CPU-lab backends on the frozen numeric workload."""

import argparse
from datetime import datetime, timezone
import json
import math
import os
from pathlib import Path
import platform
import re
import struct
import subprocess
import tempfile
import time
import tomllib

from native import ROOT, sha256, summarize

FIXTURES = ROOT / "bench/fixtures"
LAB = ROOT / "tools/cpu-lab"
NAMES = ("affine", "window", "contrast", "guarded")
BACKENDS = ("cranelift", "llvm")
MACHINES = {"aarch64": 183, "x86_64": 62}
TRIPLES = {arch: f"{arch}-unknown-linux-gnu" for arch in MACHINES}
BATCH, WARMUPS = 4096, 8
CFLAGS = ("-std=c11", "-O2", "-fno-fast-math", "-ffp-contract=off")

# These statuses are independently fixed by the frozen ordered IR. A pair
# of matching backend regressions must still fail the oracle.
STATUS = {
    "affine": (0, 0, 0, 21, 25, 0),
    "window": (0, 0, 0, 0, 0, 0, 0),
    "contrast": (0, 0, 30, 30, 27, 21),
    "guarded": (0, 0, 37, 21, 21, 27),
}
SOURCE_SHA256 = "43af55932b43b6ea681a26187738bbe4158878e3454006eb2f18516e179cef8e"
CASES_SHA256 = "aa2b12099ee6be10e63abd1a08e4b0a160c6ae5f7eab52670e00df2a105b56f5"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read_fixtures(directory=FIXTURES):
    source = directory / "numeric.viz"
    cases = directory / "numeric.json"
    expected = directory / "numeric.expected.json"
    pinned = json.loads(expected.read_text())
    require(pinned["schema"] == "viz-lang:numeric-artifacts@1", "wrong frozen artifact schema")
    require(sha256(source) == pinned["source_sha256"] == SOURCE_SHA256, "numeric.viz changed")
    require(sha256(cases) == pinned["cases_sha256"] == CASES_SHA256, "numeric.json changed")
    require(set(pinned["artifacts"]) == set(NAMES), "wrong frozen artifact names")
    return source, json.loads(cases.read_text()), sha256(expected)


def f64_bits(value):
    return struct.unpack("<Q", struct.pack("<d", float(value)))[0]


def oracle_header(cases):
    require(set(cases) == set(NAMES), "wrong oracle names")
    lines = ["static const struct oracle_case cases[] = {"]
    for name in NAMES:
        require(len(cases[name]) == len(STATUS[name]), "wrong oracle case count")
        for (values, expected), status in zip(cases[name], STATUS[name], strict=True):
            require(len(values) == 3 and all(math.isfinite(float(v)) for v in values),
                    "invalid oracle argument")
            if status:
                code = {("guarded", 21): "E_REQUIRES", ("guarded", 37): "E_ENSURES"}.get(
                    (name, status), "E_TRAP")
                require(expected == code, "frozen status disagrees with diagnostic")
                output = 0
            else:
                require(math.isfinite(float(expected)), "invalid oracle result")
                output = f64_bits(expected)
            args = ", ".join(f"UINT64_C(0x{f64_bits(v):016x})" for v in values)
            lines.append(f'    {{"{name}", {{{args}}}, UINT64_C(0x{output:016x}), {status}}},')
    return "\n".join([*lines, "};", ""])


def reference_checksum(name):
    total = 0.0
    for i in range(BATCH):
        a, b, c = (i % 257) / 32, 1 + (i % 16) / 16, 2 + (i % 7) / 8
        match name:
            case "affine":
                value = a * b + c
            case "window":
                x = a if a >= b else b
                value = x if x <= c else c
            case "contrast":
                value = (a - b) / (a + b) * c
            case "guarded":
                value = a / b + c
            case _:
                raise ValueError("unknown workload")
        total += value
    return total


def launch(argv, cwd, label):
    # Keep JSON parsing outside the wall-clock sample and avoid pipe
    # backpressure. wait4 attributes RSS to the direct child.
    with tempfile.TemporaryFile(dir=cwd) as out, tempfile.TemporaryFile(dir=cwd) as err:
        start = time.perf_counter_ns()
        child = subprocess.Popen(argv, cwd=cwd, stdout=out, stderr=err)
        _, status, usage = os.wait4(child.pid, 0)
        elapsed = time.perf_counter_ns() - start
        child.returncode = os.waitstatus_to_exitcode(status)
        if child.returncode:
            err.seek(0)
            detail = err.read().decode(errors="replace")[-1000:]
            raise RuntimeError(f"{label} failed with status {child.returncode}: {detail}")
        out.seek(0)
        return out.read(), {"wall_ns": elapsed, "peak_rss_bytes": usage.ru_maxrss * 1024}


def batch_report(reply, name, count, checksum, *, jit):
    require(reply.get("name") == name and reply.get("batch") == BATCH
            and reply.get("warmups") == WARMUPS, "wrong measured workload")
    samples = reply.get("samples_ns")
    require(isinstance(samples, list) and len(samples) == count
            and all(type(value) is int and value > 0 for value in samples), "invalid batch samples")
    require(type(reply.get("first_call_ns")) is int and reply["first_call_ns"] > 0,
            "invalid first-call sample")
    require(reply.get("checked_cases") == len(STATUS[name]), "wrong checked case count")
    require(type(reply.get("checksum")) in (int, float)
            and f64_bits(reply["checksum"]) == f64_bits(checksum), "batch checksum differs")
    if jit:
        require(reply.get("nonfinite_cases") == 9 and reply.get("statuses") == list(STATUS[name]),
                "JIT status sequence differs from frozen oracle")
    else:
        peak = reply.get("runner_peak_rss_bytes")
        require(type(peak) is int and peak >= 0, "invalid runner memory observation")
    keys = ("name", "batch", "warmups", "samples_ns", "first_call_ns", "checked_cases", "checksum")
    extra = ("statuses", "nonfinite_cases") if jit else ("runner_peak_rss_bytes",)
    return {key: reply[key] for key in (*keys, *extra)}


def elf_machine(path):
    with path.open("rb") as stream:
        header = stream.read(64)
    require(len(header) == 64 and header[:7] == b"\x7fELF\x02\x01\x01",
            "expected little-endian ELF64 object")
    kind, machine, version = struct.unpack_from("<HHI", header, 16)
    require(kind == 1 and version == 1, "expected relocatable ELF object")
    return machine


def check_symbols(symbols):
    defined = []
    for line in symbols.splitlines():
        fields = line.split()
        if (len(fields) >= 8 and re.fullmatch(r"[0-9]+:", fields[0])
                and fields[4] in ("GLOBAL", "WEAK", "UNIQUE") and fields[6] != "UND"):
            defined.append((fields[7], fields[3], fields[4], fields[5]))
    require(defined == [("viz_entry", "FUNC", "GLOBAL", "DEFAULT")], "wrong ELF exports")


def checked_clock(value):
    stages = value.get("stages_ns") if isinstance(value, dict) else None
    require(isinstance(stages, dict) and stages
            and all(re.fullmatch(r"[a-z][a-z0-9_]{0,40}", name)
                    and type(ns) is int and ns >= 0 for name, ns in stages.items())
            and type(value.get("total_ns")) is int and value["total_ns"] >= sum(stages.values()),
            "invalid compile timing stages")
    return {"total_ns": value["total_ns"], "stages_ns": stages}


def checked_memory(value):
    require(isinstance(value, dict), "missing CPU-lab memory observation")
    keys = ("rss_kib", "peak_kib", "virtual_exec_bytes")
    require(all(value.get(key) is None or type(value[key]) is int and value[key] >= 0
                for key in keys), "invalid CPU-lab memory observation")
    return {key: value.get(key) for key in keys}


def checked_lab_reply(reply, backend, action, name, triple, compiles):
    require(reply.get("schema") == "viz-lang:cpu-lab@1"
            and [reply.get(k) for k in ("backend", "action", "name", "host")]
            == [backend, action, name, triple], "wrong CPU-lab response identity")
    for key in ("checker", "definition"):
        require(re.fullmatch(r"[a-f0-9]{64}", reply.get(key, "")), "invalid checked identity")
    require(type(reply.get("steps")) is int and reply["steps"] > 0, "missing checked steps")
    result = {key: reply[key] for key in ("schema", "backend", "action", "name", "host",
                                          "checker", "definition", "steps")}
    for key in ("frontend", "first_compile"):
        result[key] = checked_clock(reply.get(key))
    for key in (("repeated", "repeated_frontend") if action == "bench" else ("repeated",)):
        samples = reply.get(key)
        require(isinstance(samples, list) and len(samples) == compiles, "wrong compile sample count")
        result[key] = [checked_clock(sample) for sample in samples]
    for key in (("memory_before", "memory_loaded", "memory_after") if action == "bench"
                else ("memory_before", "memory_after")):
        result[key] = checked_memory(reply.get(key))
    if action == "object":
        target = reply.get("target")
        require(target in TRIPLES.values() and type(reply.get("bytes")) is int,
                "invalid emitted object metadata")
        result.update(target=target, bytes=reply["bytes"])
    return result


def version(command, *args):
    reply = subprocess.run([command, *args], capture_output=True, text=True, timeout=10)
    require(reply.returncode == 0 and reply.stdout.strip(), "could not identify tool version")
    return re.sub(r"(?<![\w/])/(?:[^\s()]+)", "<path>", reply.stdout.strip().splitlines()[0])


def environment():
    readings = []
    for sensor in Path("/sys/class/thermal").glob("thermal_zone*/temp"):
        try:
            raw = int(sensor.read_text())
        except (OSError, ValueError):
            continue
        if 0 < raw < 200_000:
            readings.append(raw / 1000)
    return {"load_average": list(os.getloadavg()), "max_reported_thermal_c": max(readings, default=None)}


def thermal_warnings(before, after):
    initial, final = (measure["max_reported_thermal_c"] for measure in (before, after))
    if initial is None or final is None:
        return ["Thermal sensors unavailable. Record external thermal and load conditions."]
    warnings = []
    if max(initial, final) >= 75:
        warnings.append("A reported thermal sensor reached 75 °C. Check device-specific throttling limits.")
    if abs(final - initial) >= 5:
        warnings.append("Maximum reported thermal temperature changed by at least 5 °C during the run.")
    return warnings


def compilation_metrics(records, host):
    """Keep first use, repeated compilation and per-process overhead distinct."""
    def group(runs):
        def compile_costs(lanes):
            return {
                "first_ns": summarize([lane["first_compile"]["total_ns"] for lane in lanes]),
                "repeated_ns": summarize([entry["total_ns"] for lane in lanes for entry in lane["repeated"]]),
                "process_peak_rss_bytes": summarize([lane["process"]["peak_rss_bytes"] for lane in lanes]),
            }

        jit = compile_costs([run["jit"] for run in runs])
        jit["first_call_ns"] = summarize([run["jit"]["first_call_ns"] for run in runs])
        objects = {}
        for triple in TRIPLES.values():
            lanes = [run["objects"][triple] for run in runs]
            objects[triple] = compile_costs(lanes) | {"bytes": lanes[0]["bytes"]}
        native = {
            "target": host,
            "link_wall_ns": summarize([run["aot"]["link"]["wall_ns"] for run in runs]),
            "first_call_ns": summarize([run["aot"]["first_call_ns"] for run in runs]),
            "process_peak_rss_bytes": summarize([run["aot"]["process"]["peak_rss_bytes"] for run in runs]),
        }
        peaks = [run["aot"]["runner_peak_rss_bytes"] for run in runs]
        native["runner_peak_rss_bytes"] = summarize(peaks) if all(peaks) else None
        return {"jit": jit, "objects": objects, "linked_aot": native}

    return {name: {backend: group([r for r in records if r["name"] == name and r["backend"] == backend])
                   for backend in BACKENDS} for name in NAMES}


def benchmark(args):
    host = platform.machine()
    require(platform.system() == "Linux" and host in MACHINES, "requires Linux AArch64 or x86-64")
    source, cases, expected_hash = read_fixtures()
    checksums = {name: reference_checksum(name) for name in NAMES}
    lock = LAB / "Cargo.lock"
    packages = tomllib.loads(lock.read_text())["package"]
    crate_versions = {p["name"]: p["version"] for p in packages
                      if p["name"] in ("cranelift-codegen", "target-lexicon")}
    tools = {
        "cc": version(args.cc, "--version"),
        "readelf": version(args.readelf, "--version"),
        "llvm_config": version(args.llvm_config, "--version"),
        "crate_versions_in_checkout_lock": crate_versions,
    }
    start = environment()
    scratch = ROOT / "target"
    scratch.mkdir(exist_ok=True)
    records = []
    controls = []
    identities = {}
    object_hashes = {}
    with tempfile.TemporaryDirectory(prefix="cpu-comparison-", dir=scratch) as directory:
        work = Path(directory)
        header = work / "cases.h"
        header.write_text(oracle_header(cases))
        runner = work / "runner.o"
        _, runner_build = launch([args.cc, *CFLAGS, "-I", str(work), "-c",
                                  str(LAB / "runner.c"), "-o", str(runner)], work, "compile C runner")
        runner_hash = sha256(runner)
        header_hash = sha256(header)

        def host_aot(name, path, stem):
            executable = work / f"{stem}-runner"
            _, link = launch([args.cc, str(runner), str(path), "-o", str(executable)],
                             work, "link host AOT object")
            raw, process = launch([executable, name, str(args.samples)], work, "run host AOT")
            return {
                **batch_report(json.loads(raw), name, args.samples, checksums[name], jit=False),
                "link": link, "process": process, "executable_bytes": executable.stat().st_size,
                "executable_sha256": sha256(executable),
            }

        control_objects = {}
        for name in NAMES:
            path = work / f"baseline-{name}.o"
            _, compilation = launch([args.cc, *CFLAGS, "-DVIZ_" + name.upper(), "-c",
                                     str(LAB / "baseline.c"), "-o", str(path)], work, "compile C control")
            control_objects[name] = (path, compilation)
        for round_index in range(args.rounds):
            for name_index, name in enumerate(NAMES):
                order = BACKENDS if (round_index + name_index) % 2 == 0 else BACKENDS[::-1]
                position = (round_index + name_index) % 3
                order = order[:position] + ("c",) + order[position:]
                for backend in order:
                    record = {"round": round_index + 1, "name": name, "backend": backend}
                    stem = f"{round_index}-{name}-{backend}"
                    if backend == "c":
                        path, compilation = control_objects[name]
                        controls.append(record | {"object_sha256": sha256(path), "compile": compilation,
                                                  "aot": host_aot(name, path, stem)})
                        continue

                    def cpu_reply(action, *options):
                        raw, process = launch(
                            [args.binary, action, backend, str(source), name, *options],
                            work, f"{backend} {name} {action}")
                        reply = json.loads(raw)
                        report = checked_lab_reply(reply, backend, action, name,
                                                   TRIPLES[host], args.compiles)
                        if action == "bench":
                            report.update(batch_report(reply, name, args.samples, checksums[name], jit=True))
                        identity = [report[k] for k in ("checker", "definition", "steps")]
                        require(identities.setdefault(name, identity) == identity,
                                "checker or definition differs between runs")
                        return {**report, "process": process}

                    record["jit"] = cpu_reply("bench", str(args.samples), str(args.compiles))
                    objects = record["objects"] = {}
                    for arch, triple in TRIPLES.items():
                        path = work / f"{stem}-{arch}.o"
                        report = cpu_reply("object", triple, str(path), str(args.compiles))
                        require(report.get("target") == triple and report.get("bytes") == path.stat().st_size
                                and elf_machine(path) == MACHINES[arch], "wrong object architecture or size")
                        symbols = subprocess.check_output([args.readelf, "--wide", "--syms", path], text=True)
                        check_symbols(symbols)
                        object_hash = sha256(path)
                        require(object_hashes.setdefault((backend, name, triple), object_hash) == object_hash,
                                "object bytes differ across fresh processes")
                        objects[triple] = {**report, "sha256": object_hash, "elf_machine": MACHINES[arch],
                                           "export": "viz_entry", "executed_on_host": arch == host}
                        if arch == host:
                            record["aot"] = host_aot(name, path, stem)
                    records.append(record)
    finish = environment()
    metrics = {
        name: {
            backend: {mode: summarize([ns for r in records if r["name"] == name and r["backend"] == backend
                                       for ns in r[mode]["samples_ns"]]) for mode in ("jit", "aot")}
            for backend in BACKENDS
        } for name in NAMES
    }
    for name in NAMES:
        metrics[name]["c"] = {"aot": summarize([ns for r in controls if r["name"] == name
                                               for ns in r["aot"]["samples_ns"]])}
    return {
        "schema": "viz-lang:cpu-native-comparison@1",
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "environment": {"host_triple": TRIPLES[host], "kernel": platform.release(),
                        "python": platform.python_version(), "before": start, "after": finish,
                        "thermal_warnings": thermal_warnings(start, finish), "tools": tools},
        "inputs": {"source_sha256": SOURCE_SHA256, "cases_sha256": CASES_SHA256,
                   "artifacts_manifest_sha256": expected_hash, "runner_sha256": sha256(LAB / "runner.c"),
                   "control_sha256": sha256(LAB / "baseline.c"),
                   "runner_object_sha256": runner_hash, "oracle_header_sha256": header_hash,
                   "cpu_lab_sha256": sha256(Path(args.binary)), "cargo_lock_sha256": sha256(lock),
                   "harness_sha256": sha256(Path(__file__))},
        "workload": {"batch": BATCH, "warmups": WARMUPS, "samples_per_run": args.samples,
                     "compiles_per_run": args.compiles, "rounds": args.rounds,
                     "compiler_flags": CFLAGS, "scope": "4096 scalar calls, status accumulation and checksum",
                     "calls": {"jit": "indirect through entry pointer in Rust",
                               "aot": "direct linked calls from the common C runner"},
                     "backend_policy": {"cranelift": "ISA baseline, speed",
                                        "llvm": "generic baseline, default<O2>"},
                     "units": {"timing": "ns", "peak_rss": "bytes"}},
        "runner_build": runner_build, "batch_metrics_ns": metrics, "runs": records, "c_controls": controls,
        "compilation_metrics": compilation_metrics(records, TRIPLES[host]),
        "limits": [
            "Foreign objects receive ELF architecture and symbol inspection only.",
            "Process wall time includes launch, checks, measured work and process exit.",
            "JIT RSS is for one lab binary built with both backends. A process maps libLLVM only after its "
            "first llvm request, so Cranelift runs exclude that library.",
            "Child wait4 peak RSS can include the launcher before exec. The runner samples its own VmHWM separately.",
            "The C control is compiled once per kernel and relinked for each round. Only AOT execution is comparable.",
            "Compare backend timings within each call mode. The Rust and C harnesses differ.",
            "Thermal observations are snapshots and cannot rule out throttling or concurrent activity.",
            "Local tool versions and checkout lock contents are recorded separately from binary hashes.",
        ],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", dest="binary", type=lambda p: str(Path(p).resolve()),
                        default=str(ROOT / "target/cpu-lab/release/viz-cpu-lab"))
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--samples", type=int, default=31)
    parser.add_argument("--compiles", type=int, default=5)
    parser.add_argument("--rounds", type=int, default=2)
    parser.add_argument("--cc", default=os.environ.get("CC", "cc"))
    parser.add_argument("--readelf", default="readelf")
    parser.add_argument("--llvm-config", default="llvm-config-19")
    args = parser.parse_args()
    if not (1 <= args.samples <= 10000 and 1 <= args.compiles <= 10000 and 1 <= args.rounds <= 20):
        parser.error("expected samples and compiles in 1..10000 and rounds in 1..20")
    report = benchmark(args)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")


if __name__ == "__main__":
    main()
