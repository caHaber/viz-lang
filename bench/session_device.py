#!/usr/bin/env python3
"""Verify and measure a prebuilt viz session on its native WebGPU adapter."""
import argparse
import hashlib
import json
import math
import platform
import select
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def encode(value):
    return json.dumps(value, separators=(",", ":"), allow_nan=False).encode()


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def source(gain):
    return f"chart replay(x:f64,y:f64){{compute gpu;missing reject;scatter(x,y*{gain});}}"


def word(value):
    return struct.unpack("<I", struct.pack("<f", value))[0]


def stats(values):
    ordered = sorted(values)
    return {"p50_ms": ordered[math.ceil(len(ordered) * .50) - 1] / 1e6,
            "p95_ms": ordered[math.ceil(len(ordered) * .95) - 1] / 1e6,
            "raw_ns": values}


def transfers(upload=0, inspection=0, submits=0, waits=0, maps=0):
    return {"upload_bytes": upload, "automatic_readback_bytes": 0,
            "inspection_readback_bytes": inspection, "queue_submissions": submits,
            "queue_waits": waits, "inspection_maps": maps}


class Session:
    def __init__(self, child, timeout):
        self.child = child
        self.timeout = timeout

    def request(self, payload, error=None):
        data = encode(payload) + b"\n"
        require(len(data) <= 4 * 1024 * 1024, "request exceeds the JSON-lines limit")
        started = time.perf_counter_ns()
        self.child.stdin.write(data)
        self.child.stdin.flush()
        require(select.select([self.child.stdout], [], [], self.timeout)[0],
                f"session timed out during {payload['op']}")
        line = self.child.stdout.readline()
        end = time.perf_counter_ns()
        require(bool(line), f"session ended during {payload['op']}")
        reply = json.loads(line)
        if error:
            require(reply.get("error", {}).get("code") == error,
                    f"expected {error} from {payload['op']}")
            return end - started, reply["error"]
        require("ok" in reply, f"{payload['op']} rejected the request: {reply.get('error', {}).get('code')}")
        return end - started, reply["ok"]

    def device(self, action, error=None, **fields):
        return self.request({"op": "device", "request": {"action": action, **fields}}, error)


def verify_transfer(reply, expected, stage):
    require(reply["transfers"] == expected, f"{stage} transfer accounting changed")


def exercise(session, row_count, samples, warmups, inspect_count):
    rows = [[(i % 97 - 48) / 16, (i % 113 - 56) / 32] for i in range(row_count)]
    opened_ns, opened = session.device("open")
    device = opened["device"]
    require(opened["target"] == "webgpu" and type(opened["adapter"]["software"]) is bool,
            "missing native WebGPU adapter evidence")
    verify_transfer(opened, transfers(), "open")
    input_bytes = 8 * row_count
    output_bytes = 16 * row_count

    def check(text):
        return session.request({"op": "check", "source": text})

    def upload(checked):
        elapsed, report = session.device("upload", device=device, program=checked["program"],
                                         name="replay", rows=rows)
        require(report["input_rows"] == row_count and report["abi"]["precision"] == "f32",
                "unexpected upload shape")
        require(report["upload_method"] == "mapped_at_creation", "upload method changed")
        verify_transfer(report, transfers(upload=input_bytes), "upload")
        return elapsed, report

    def run(buffer, checked, reused):
        dispatch_ns, dispatched = session.device("dispatch", device=device, buffer=buffer,
                                                  program=checked["program"], name="replay")
        wait_ns, waited = session.device("wait", device=device)
        verify_transfer(dispatched, transfers(submits=1), "dispatch")
        verify_transfer(waited, transfers(waits=1), "wait")
        require(dispatched["output_records"] == row_count and dispatched["compute_dispatches"] == 1
                and dispatched["input_reused"] and dispatched["output_reused"] == reused,
                "unexpected dispatch or buffer reuse")
        require(waited["queue"]["completed_through"] == dispatched["submission"],
                "queue completion does not cover the dispatch")
        return {"dispatch_ns": dispatch_ns, "wait_ns": wait_ns, "dispatch_plus_wait_ns": dispatch_ns + wait_ns}, dispatched

    def inspect(buffer, dispatched, gain):
        elapsed, read = session.device("inspect", device=device, buffer=buffer,
                                       revision=dispatched["revision"], start=0, count=inspect_count)
        expected = [[word(x), word(y * gain), word(0.0), word(1.0)] for x, y in rows[:inspect_count]]
        require(read["words"] == expected and read["precision"] == "f32",
                "explicit vec4 inspection differs from the independent binary32 reference")
        require(read["staging_bytes"] == 16 * inspect_count
                and read["result_submission"] == dispatched["submission"],
                "inspection did not identify its input revision or staging size")
        verify_transfer(read, transfers(inspection=16 * inspect_count, submits=1, waits=1, maps=1),
                        "explicit inspection")
        return elapsed

    first_check_ns, first = check(source(1.0))
    first_upload_ns, saved = upload(first)
    retained = saved["buffer"]
    require(saved["storage"]["reserved_bytes"] == input_bytes + output_bytes,
            "retained allocation budget does not cover the planned output")
    cold_times, previous = run(retained, first, False)
    inspect(retained, previous, 1.0)

    _, incompatible = check("chart replay(t:f64,y:f64){compute gpu;missing reject;scatter(t,y);}")
    session.device("dispatch", error="E_SESSION_DEVICE", device=device, buffer=retained,
                   program=incompatible["program"], name="replay")
    _, baseline_guard = run(retained, first, True)
    require(baseline_guard["revision"] == previous["revision"] + 1,
            "refused schema change advanced the output revision")
    previous = baseline_guard
    sample_rows = []
    for i in range(warmups + samples):
        gain = 1.0 + (i + 1) / 256.0
        check_ns, edited = check(source(gain))
        require(edited["cache"]["program"] is False, "edit reused an exact-source check")
        edit_times, preview = run(retained, edited, True)
        require(preview["kernel"] != previous["kernel"], "edited kernel identity did not change")
        session.device("inspect", error="E_SESSION_DEVICE", device=device, buffer=retained,
                       revision=previous["revision"], start=0, count=1)
        previous = preview
        pair = {}
        # Both measured lanes use the kernel already submitted by the edit.
        # Reverse the lane order to balance cache state and thermal drift.
        order = ("retained", "fresh") if i % 2 else ("fresh", "retained")
        for lane in order:
            fresh = lane == "fresh"
            if fresh:
                upload_ns, added = upload(edited)
                chosen = added["buffer"]
            else:
                upload_ns = 0
                chosen = retained
            times, result = run(chosen, edited, not fresh)
            require(result["kernel"] == preview["kernel"], "pair used different checked kernels")
            require(result["storage"]["input_bytes"] == input_bytes * (2 if fresh else 1)
                    and result["storage"]["output_bytes"] == output_bytes * (2 if fresh else 1)
                    and result["storage"]["buffers"] == (2 if fresh else 1),
                    "resident logical footprint changed within a lane")
            inspection_ns = inspect(chosen, result, gain)
            pair[lane] = {**times, "upload_ns": upload_ns, "inspection_ns": inspection_ns,
                          "upload_dispatch_wait_ns": upload_ns + times["dispatch_plus_wait_ns"],
                          "dispatch_transfers": result["transfers"], "storage": result["storage"]}
            if fresh:
                _, released = session.device("release", device=device, buffer=chosen)
                require(released["released_bytes"] == input_bytes + output_bytes,
                        "fresh buffer release did not retire its logical allocation")
                verify_transfer(released, transfers(), "release")
            else:
                previous = result
        if i >= warmups:
            sample_rows.append({"gain": gain, "kernel": preview["kernel"], "edit_check_ns": check_ns,
                                "edited_preview": edit_times, **pair})
    _, released = session.device("release", device=device, buffer=retained)
    require(released["storage"]["reserved_bytes"] == 0, "retained allocation did not release")
    session.device("close", device=device)
    session.device("wait", error="E_SESSION_DEVICE", device=device)

    fields = ("dispatch_ns", "wait_ns", "dispatch_plus_wait_ns", "upload_dispatch_wait_ns", "inspection_ns")
    summary = {lane: {key: stats([sample[lane][key] for sample in sample_rows]) for key in fields}
               for lane in ("fresh", "retained")}
    summary["fresh"]["upload_ns"] = stats([sample["fresh"]["upload_ns"] for sample in sample_rows])
    summary["edit_check"] = stats([sample["edit_check_ns"] for sample in sample_rows])
    summary["edited_preview"] = {key: stats([sample["edited_preview"][key] for sample in sample_rows])
                                 for key in ("dispatch_ns", "wait_ns", "dispatch_plus_wait_ns")}
    summary["paired_fresh_minus_retained"] = {
        key: stats([sample["fresh"][key] - sample["retained"][key] for sample in sample_rows])
        for key in ("dispatch_plus_wait_ns", "upload_dispatch_wait_ns")
    }
    # Publish adapter labels only if they contain no filesystem path.
    metadata = {key: opened["adapter"][key] for key in ("backend", "device_type", "software")}
    for key in ("name", "driver"):
        label = opened["adapter"][key]
        metadata[key] = label if len(label) <= 128 and all(32 <= ord(ch) <= 126 and ch not in "/\\" for ch in label) else None
    return {"adapter": metadata, "rows_sha256": hashlib.sha256(encode(rows)).hexdigest(),
            "source_sha256": hashlib.sha256(source(1.0).encode()).hexdigest(),
            "workload": {"rows": row_count, "samples": samples, "warmups": warmups,
                         "inspected_records_per_lane": inspect_count},
            "payloads": {"input_upload_bytes_per_buffer": input_bytes, "output_bytes_per_buffer": output_bytes,
                         "inspection_bytes_per_lane": inspect_count * 16,
                         "automatic_readback_bytes": 0, "dispatch_upload_bytes": 0},
            "cold_once_ns": {"device_open": opened_ns, "first_check": first_check_ns,
                             "initial_upload": first_upload_ns, **cold_times},
            "summary": summary, "pairs": sample_rows}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--viz", type=Path, required=True, help="path to an existing native executable")
    parser.add_argument("--samples", type=int, default=31)
    parser.add_argument("--warmups", type=int, default=5)
    parser.add_argument("--rows", type=int, default=8192)
    parser.add_argument("--inspect", type=int, default=8)
    parser.add_argument("--timeout", type=float, default=60.0)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if not (1 <= args.samples <= 200 and 0 <= args.warmups <= 30 and 1 <= args.rows <= 50000
            and 1 <= args.inspect <= min(args.rows, 1024) and 1 <= args.timeout <= 300):
        parser.error("invalid workload or timeout range")
    executable = args.viz.resolve()
    try:
        with tempfile.TemporaryDirectory(prefix="viz-device-session-") as directory:
            with subprocess.Popen([executable, "session"], cwd=directory, stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as child:
                try:
                    result = exercise(Session(child, args.timeout), args.rows, args.samples, args.warmups,
                                      args.inspect)
                    child.stdin.close()
                    require(child.wait(timeout=args.timeout) == 0, "session ended unsuccessfully")
                finally:
                    if child.poll() is None:
                        child.kill()
        with executable.open("rb") as binary:
            binary_sha256 = hashlib.file_digest(binary, "sha256").hexdigest()
        report = {"format": "viz-lang:session-device-bench@1",
                  "binary_sha256": binary_sha256,
                  "host": {"arch": platform.machine(), "os": platform.system(), "kernel": platform.release(),
                           "python": platform.python_version()},
                  "measurement": {"clock": "Python monotonic request round-trip after JSON encoding",
                                  "fresh": "new input and output allocation on the same device with edited shader primed",
                                  "retained": "same input and output allocation and same primed shader",
                                  "wait": "explicit device queue completion, including the host request round-trip",
                                  "inspection": "separate explicit bounded staging copy and map, after the wait",
                                  "process_startup": "first open can include remaining process startup; spawn itself is outside the timer"}, **result}
        text = json.dumps(report, indent=2) + "\n"
        if args.out:
            args.out.write_text(text, encoding="utf8")
        else:
            sys.stdout.write(text)
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        parser.exit(1, f"session-device: {error}\n")


if __name__ == "__main__":
    main()
