#!/usr/bin/env python3
"""Compare serial and concurrent guarded viz proposals on fresh stores."""
from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from dataclasses import dataclass
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import shutil
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "target" / "bench" / "collaboration"
SCENARIOS = ("independent", "contended", "shared_law_cold", "shared_law_reused")
SHARED_LAW = "shared_capacity"
LAW_CASES = 128
SCHEDULES = ("serial", "concurrent")


class BenchmarkError(Exception):
    """A measurement failed its workload or publication assertions."""


@dataclass(frozen=True)
class Proposal:
    request: dict
    bindings: dict
    law: dict | None = None


@dataclass(frozen=True)
class ChildResult:
    returncode: int
    stdout: str
    stderr: str
    elapsed_ms: float

    def payload(self) -> dict | list:
        output = self.stdout if self.returncode == 0 else self.stderr
        try:
            return json.loads(output)
        except json.JSONDecodeError:
            raise BenchmarkError("viz returned an invalid JSON response") from None


class Viz:
    def __init__(self, binary: Path, timeout: float):
        if not binary.is_file() or not os.access(binary, os.X_OK):
            raise BenchmarkError("provide a runnable viz executable with --binary")
        self.binary = binary
        self.timeout = timeout

    def run(self, db: Path, *args: str, source: str | None = None) -> ChildResult:
        started = time.perf_counter_ns()
        try:
            child = subprocess.run(
                [self.binary, "--db", db, *args],
                input=source,
                text=True,
                capture_output=True,
                timeout=self.timeout,
            )
        except (OSError, subprocess.TimeoutExpired) as error:
            raise BenchmarkError(f"viz {args[0]} failed to run ({type(error).__name__})") from None
        return ChildResult(child.returncode, child.stdout, child.stderr, elapsed_ms(started))

    def checked(self, db: Path, *args: str, source: str | None = None) -> dict | list:
        child = self.run(db, *args, source=source)
        result = child.payload()
        if child.returncode:
            code = result.get("code", "unknown") if isinstance(result, dict) else "unknown"
            raise BenchmarkError(f"viz {args[0]} rejected the setup or verification ({code})")
        return result


def elapsed_ms(started: int) -> float:
    return (time.perf_counter_ns() - started) / 1_000_000


def encode(value: dict) -> str:
    return json.dumps(value, separators=(",", ":"), ensure_ascii=False)


def chart_name(index: int) -> str:
    return f"fleet{index:02d}"


def source_for(agents: int) -> str:
    return "\n".join(
        f'pub chart {chart_name(i)}(x:f64, y:f64) {{ '
        f'title "Fleet {i:02d}"; axes "Sample", "Signal"; missing reject; line(x,y); }}'
        for i in range(agents)
    )


def inspect(viz: Viz, db: Path, chart: str, data: Path) -> tuple[dict, str]:
    packet = viz.checked(db, "studio-db", chart, str(data))
    fields = viz.checked(db, "fields", "-", chart, source=packet["source"])
    descriptor = next(field for field in fields if field["id"] == "marks/0/x")
    return packet, descriptor["hash"]


def guarded_patch(viz: Viz, db: Path, inspected: tuple[dict, str], expression: str) -> Proposal:
    packet, field_hash = inspected
    name = packet["name"]
    patch = {
        "base": packet["revision"],
        "fields": {name: [{"id": "marks/0/x", "hash": field_hash, "value": expression}]},
    }
    preview = viz.checked(db, "preview", "-", source=encode(patch))
    if preview["committed"] is not None or preview["head_before"] != packet["revision"]:
        raise BenchmarkError("proposal preparation must leave the common head unchanged")
    patch["studio"] = {
        "name": name,
        "before": packet["id"],
        "after": preview["definition_changes"][name]["after"]["id"],
        "checker": packet["checker"],
        "rules": packet["rules"],
        "data_id": packet["data_id"],
    }
    return Proposal(patch, preview["definition_changes"])


def law_source(agents: int) -> str:
    members = [f"capacity{i:02d}" for i in range(agents)]
    # A shallow sum keeps the source valid at the maximum supported agent count.
    scores = []
    for i in range(0, agents, 8):
        terms = " + ".join(f"{member}()" for member in members[i:i + 8])
        scores.append(f"({terms})")
    total = " + ".join(scores)
    return "\n".join([
        source_for(1),
        *(f"fn {member}()->i64 {{ 0 }}" for member in members),
        f"law {SHARED_LAW}(case:i64 in 0..={LAW_CASES - 1}) {{ case >= 0 && {total} <= 1 }}",
    ])


def law_proposals(viz: Viz, db: Path, agents: int, reuse: bool) -> list[Proposal]:
    base = 1
    if reuse:
        for i in range(agents):
            for amount in ["1", "0"]:
                request = {"base": base, "bodies": {f"capacity{i:02d}": amount}}
                head = viz.checked(db, "apply", "-", source=encode(request))["committed"]
                if head != base + 1:
                    raise BenchmarkError("law cache setup did not publish its expected revision")
                base = head
    proposals = []
    for i in range(agents):
        request = {"base": base, "bodies": {f"capacity{i:02d}": "1"}}
        preview = viz.checked(db, "preview", "-", source=encode(request))
        law = preview["laws"][SHARED_LAW]
        if (preview["head_before"] != base or preview["committed"] is not None
                or law["cases"] != LAW_CASES or law["reused"] != reuse):
            raise BenchmarkError("law preview did not establish its expected cache state")
        proposals.append(Proposal(request, preview["definition_changes"], law))
    return proposals


def run_batch(viz: Viz, db: Path, patches: list[Proposal], schedule: str):
    payloads = [encode(patch.request) for patch in patches]
    if schedule == "serial":
        started = time.perf_counter_ns()
        children = [viz.run(db, "apply", "-", source=payload) for payload in payloads]
        return children, elapsed_ms(started)

    gate = threading.Barrier(len(payloads) + 1, timeout=viz.timeout)

    def apply(payload: str) -> ChildResult:
        gate.wait()
        return viz.run(db, "apply", "-", source=payload)

    with ThreadPoolExecutor(max_workers=len(payloads)) as workers:
        pending = [workers.submit(apply, payload) for payload in payloads]
        started = time.perf_counter_ns()
        gate.wait()
        children = [task.result() for task in pending]
        return children, elapsed_ms(started)


def outcomes(children: list[ChildResult], patches: list[Proposal], scenario: str):
    attempts, accepted = [], []
    for agent, (child, patch) in enumerate(zip(children, patches, strict=True)):
        body = child.payload()
        row = {"agent": agent, "elapsed_ms": child.elapsed_ms}
        if child.returncode == 0:
            revision = body.get("committed")
            if not isinstance(revision, int) or body.get("base") != patch.request["base"]:
                raise BenchmarkError("successful apply lacked its expected revision receipt")
            row.update(status="accepted", revision=revision)
            if patch.law is not None:
                law = body["laws"].get(SHARED_LAW)
                if law != patch.law:
                    raise BenchmarkError("published law evidence differed from its preview")
                row["law"] = law
            accepted.append((revision, patch))
        else:
            code = body.get("code")
            if scenario == "contended" and code == "E_STALE":
                row.update(status="stale", error_code=code)
            elif patch.law is not None and code == "E_LAW" and body.get("definition") == SHARED_LAW:
                row.update(status="law_failed", error_code=code, law=SHARED_LAW)
            else:
                raise BenchmarkError(f"unexpected {scenario} rejection ({code})")
        attempts.append(row)
    accepted.sort(key=lambda item: item[0])
    expected = len(patches) if scenario == "independent" else 1
    base = patches[0].request["base"]
    if [revision for revision, _ in accepted] != list(range(base + 1, base + expected + 1)):
        raise BenchmarkError(f"{scenario} batch published the wrong revisions")
    return attempts, accepted


def table_state(path: Path) -> dict:
    # Compare values instead of SQLite pages. Revisions use wall-clock timestamps.
    # Discover optional user tables as well, including architecture_policy.
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
        tables = [
            name for (name,) in db.execute(
                "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'"
            )
        ]
        state = {}
        for name in tables:
            quoted = '"' + name.replace('"', '""') + '"'
            cursor = db.execute(f"SELECT * FROM {quoted}")
            indices = [
                i for i, field in enumerate(cursor.description)
                if (name, field[0]) != ("revision", "created")
            ]
            state[name] = sorted(tuple(row[i] for i in indices) for row in cursor)
        return state


def verify_bindings(state: dict, accepted: list) -> None:
    revisions = {}
    for revision, name, definition_id, *_ in state["binding"]:
        revisions.setdefault(revision, {})[name] = definition_id
    bindings = revisions[accepted[0][1].request["base"]].copy()
    for revision, patch in accepted:
        for name, expected in patch.bindings.items():
            if bindings.get(name) != expected["before"]["id"]:
                raise BenchmarkError("accepted proposal did not start from its inspected definition")
            bindings[name] = expected["after"]["id"]
        if patch.law is not None:
            updated = revisions[revision][SHARED_LAW]
            if bindings[SHARED_LAW] == updated:
                raise BenchmarkError("the shared law did not bind to the new definition")
            bindings[SHARED_LAW] = updated
        if revisions.get(revision) != bindings:
            raise BenchmarkError("published definitions differ from the inspected proposal")


def verify_batch(viz: Viz, seed: Path, db: Path, data: Path, accepted: list) -> dict:
    expected = db.with_suffix(".accepted.sqlite")
    shutil.copyfile(seed, expected)
    for revision, patch in accepted:
        replayed = viz.checked(expected, "apply", "-", source=encode(patch.request))
        if replayed.get("committed") != revision:
            raise BenchmarkError("accepted-only replay disagreed with the original commit order")
    state = table_state(db)
    verify_bindings(state, accepted)
    if state != table_state(expected):
        raise BenchmarkError("persisted state differs from accepted-only replay")

    head = accepted[-1][0]
    inspected = inspect(viz, db, chart_name(0), data)
    forged = guarded_patch(viz, db, inspected, "x + 1000.0")
    forged.request["studio"]["after"] = "0" * 64
    failed = viz.run(db, "apply", "-", source=encode(forged.request))
    if failed.returncode == 0 or failed.payload().get("code") != "E_PREVIEW":
        raise BenchmarkError("forged preview did not receive the expected rejection")
    if viz.checked(db, "verify").get("revision") != head:
        raise BenchmarkError("verified head revision disagrees with committed receipts")
    if table_state(db) != state:
        raise BenchmarkError("rejection or read-only verification changed persisted state")
    return {"head": head, "published_state_matches": True, "forged_preview": "E_PREVIEW"}


def summary(values: list[float]) -> dict | None:
    if not values:
        return None
    ordered = sorted(values)
    return {"count": len(values), "p50": statistics.median(values), "p95": ordered[math.ceil(0.95 * len(values)) - 1]}


def summarize_runs(runs: list[dict]) -> dict:
    result = {}
    for scenario in SCENARIOS:
        for schedule in SCHEDULES:
            group = [run for run in runs if run["scenario"] == scenario and run["schedule"] == schedule]
            attempts = [attempt for run in group for attempt in run["attempts"]]
            result[f"{scenario}.{schedule}"] = {
                "accepted_ms": summary([a["elapsed_ms"] for a in attempts if a["status"] == "accepted"]),
                "stale_ms": summary([a["elapsed_ms"] for a in attempts if a["status"] == "stale"]),
                "law_failed_ms": summary([a["elapsed_ms"] for a in attempts if a["status"] == "law_failed"]),
                "batch_ms": summary([run["batch_ms"] for run in group]),
                "accepted_per_second": summary([run["accepted_per_second"] for run in group]),
            }
    return result


def benchmark(viz: Viz, agents: int, samples: int) -> dict:
    WORK.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="run-", dir=WORK) as directory:
        working = Path(directory)
        seed = working / "seed.sqlite"
        data = working / "fixture.json"
        data.write_text("[[0,1],[1,2]]\n", encoding="utf-8")
        viz.checked(seed, "init", "-", source=source_for(agents))
        inspected = [inspect(viz, seed, chart_name(i), data) for i in range(agents)]
        workloads = {
            scenario: [
                guarded_patch(viz, seed, inspected[i if scenario == "independent" else 0], f"x + {i + 1}.0")
                for i in range(agents)
            ]
            for scenario in ("independent", "contended")
        }
        seeds = {scenario: seed for scenario in workloads}
        for scenario, reuse in [("shared_law_cold", False), ("shared_law_reused", True)]:
            law_seed = working / f"{scenario}.sqlite"
            viz.checked(law_seed, "init", "-", source=law_source(agents))
            workloads[scenario] = law_proposals(viz, law_seed, agents, reuse)
            seeds[scenario] = law_seed
        runs = []
        for sample in range(samples):
            order = SCHEDULES if sample % 2 == 0 else tuple(reversed(SCHEDULES))
            for scenario in SCENARIOS:
                for schedule in order:
                    db = working / f"{sample}-{scenario}-{schedule}.sqlite"
                    scenario_seed = seeds[scenario]
                    shutil.copyfile(scenario_seed, db)
                    children, wall = run_batch(viz, db, workloads[scenario], schedule)
                    attempts, accepted = outcomes(children, workloads[scenario], scenario)
                    check = verify_batch(viz, scenario_seed, db, data, accepted)
                    runs.append({
                        "sample": sample,
                        "scenario": scenario,
                        "schedule": schedule,
                        "common_base": workloads[scenario][0].request["base"],
                        "batch_ms": wall,
                        "accepted_per_second": len(accepted) * 1000 / wall,
                        "attempts": attempts,
                        "verification": check,
                    })
    digest = hashlib.sha256()
    with viz.binary.open("rb") as binary:
        for block in iter(lambda: binary.read(1024 * 1024), b""):
            digest.update(block)
    return {
        "schema_version": 2,
        "agents": agents,
        "samples": samples,
        "environment": {
            "os": platform.system(),
            "architecture": platform.machine(),
            "logical_cpus": os.cpu_count(),
            "python": platform.python_version(),
            "viz_sha256": digest.hexdigest(),
        },
        "runs": runs,
        "summary": summarize_runs(runs),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/viz")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--agents", type=int, default=8)
    parser.add_argument("--samples", type=int, default=3)
    parser.add_argument("--timeout", type=float, default=60)
    args = parser.parse_args()
    if not 2 <= args.agents <= 64 or not 1 <= args.samples <= 20:
        parser.error("agents must be 2–64 and samples must be 1–20")
    if not math.isfinite(args.timeout) or args.timeout <= 0:
        parser.error("timeout must be finite and positive")
    try:
        report = benchmark(Viz(args.binary.resolve(), args.timeout), args.agents, args.samples)
    except threading.BrokenBarrierError:
        print("collaboration benchmark failed: workers did not reach the start barrier", file=sys.stderr)
        return 1
    except BenchmarkError as error:
        print(f"collaboration benchmark failed: {error}", file=sys.stderr)
        return 1
    output = json.dumps(report, indent=2) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(output, encoding="utf-8")
    else:
        print(output, end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
