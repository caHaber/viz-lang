#!/usr/bin/env python3
"""Verify and benchmark the installed JSON-lines compiler with one Python client."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import platform
import subprocess
import tempfile
import time

from native import summarize
from standalone import FIXTURE, SOURCE, isolated, require, sha256


def exercise(command, env, work, samples):
    fixture = (FIXTURE / SOURCE).read_text(encoding="utf8")
    results = {}
    warmups = 8 if samples else 1
    active = False
    with subprocess.Popen([*command, "session"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          cwd=work, env=env) as proc:
        def request(label=None, error=None, **message):
            start = time.perf_counter_ns()
            proc.stdin.write((json.dumps(message, separators=(",", ":")) + "\n").encode())
            proc.stdin.flush()
            line = proc.stdout.readline()
            require(line, "Unexpected end of session during " + message["op"])
            reply = json.loads(line)
            elapsed = (time.perf_counter_ns() - start) / 1e6
            if label and active:
                results.setdefault(label, []).append(elapsed)
            if error:
                require(reply.get("error", {}).get("code") == error, f"Expected {error}: {reply}")
                return reply["error"]
            require("ok" in reply, f"{message['op']} failed: {reply}")
            return reply["ok"]

        initial = request(op="check", source=fixture, canonical=True)
        source = initial["canonical"]
        previous = request(op="check", source=source)
        require(previous["program"] == initial["program"], "Canonical round trip failed")
        require(source.count("1.25") == 1, "Expected a single editable gain")
        protected = previous["definitions"]["guarded"]["id"]
        for i in range(warmups + samples):
            active = i >= warmups
            warm = request("warm_check", op="check", source=source)
            require(warm["cache"]["program"] and not warm["checked"], "Warm check missed")
            gain = 1.25 + (i+1)/256
            source = initial["canonical"].replace("1.25", str(gain))
            current = request("edit_check", op="check", source=source)
            require(current["checked"] == ["scale"] and not current["cache"]["program"], "No edit")
            for name in ["scale", "profile"]:
                require(current["definitions"][name]["id"] != previous["definitions"][name]["id"],
                        f"Stale definition {name}")
            require(current["definitions"]["guarded"]["id"] == protected, "Unexpected invalidation")
            params = {"name": "scale", "program": current["program"]}
            for target in ("wasm", "webgpu"):
                built = request("emit_" + target, op="compile", target=target, **params)
                require(not built["cache"]["module"], "Unexpected hit for novel edit")
                require(built["id"] == current["definitions"]["scale"]["id"], "Wrong kernel")
                module = base64.b64decode(built["binary"], validate=True)
                require(module[:8] == b"\0asm\x01\0\0\0" and len(module) == built["bytes"], "Bad module")
                encoded = json.dumps(list(module), separators=(",", ":")).encode()
                require(built["module_hash"] == hashlib.sha256(encoded).hexdigest(), "Wrong module hash")
                if target == "webgpu":
                    require(built["receipt"] is None, "Unexpected solver receipt for an f64 kernel")
                    require(built["abi"]["precision"] == "f32" and "@compute" in built["wgsl"],
                            "Missing device metadata")
                again = request("repeat_" + target, op="compile", target=target, **params)
                require(again["cache"]["module"] and built["binary"] == again["binary"], "Wrong cache")
            value = request("interpret", op="run", args=[2], **params)
            require(value["execution"] == "interpreter" and value["value"] == 2 * gain + .5, "Bad result")
            previous = current

        request(op="check", source=source.replace("+ 0.5", "+ true"), error="E_TYPE")
        request(op="run", name="guarded", args=[-1], program=current["program"], error="E_REQUIRES")
        require(request(op="run", args=[2], **params)["value"] == value["value"], "Lost valid handle")
        profile = {"program": current["program"], "name": "profile"}
        require(request(op="graph", **profile)["nodes"], "Missing dependency graph")
        require(request(op="flow", **profile)["rows"], "Missing flow table")
        require(request(op="fields", **profile), "Missing editable fields")
        rss = None
        status = Path(f"/proc/{proc.pid}/status")
        if samples and status.is_file():
            for line in status.read_text().splitlines():
                if line.startswith("VmHWM:"):
                    rss = int(line.split()[1]) * 1024
        proc.stdin.close()
        require(proc.stdout.read() == b"" and proc.wait(timeout=10) == 0, "Session did not exit cleanly")
    if samples:
        for target in ("wasm", "webgpu"):
            results["edit_to_" + target] = [
                a+b for a, b in zip(results["edit_check"], results["emit_" + target], strict=True)]
    require(all(len(values) == samples for values in results.values()), "Lost samples")
    return {
        "checker": initial["checker"], "samples": samples, "warmups": warmups,
        "peak_rss_bytes": rss, "results_ms": {k: summarize(v) for k, v in results.items()},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--samples", type=int, default=101, help="0 verifies without timing")
    parser.add_argument("--isolate", action="store_true", help="also run correctness in Linux bubblewrap")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if not 0 <= args.samples <= 10000:
        parser.error("samples must be between 0 and 10000")
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        env = {"PATH": str(work / "empty-path"), "HOME": tmp, "LC_ALL": "C"}
        if args.isolate:
            exercise(isolated(binary, work), env, work, 0)
        result = exercise([str(binary)], env, work, args.samples)
        require(not list(work.iterdir()), "Session created files")
    result.update({
        "schema": "viz-lang:session-bench@1", "system": platform.system(), "machine": platform.machine(),
        "binary_sha256": sha256(binary), "source_sha256": sha256(FIXTURE / SOURCE),
        "validation": "bubblewrap" if args.isolate else "empty_path",
        "client": platform.python_version(),
        "measurement": "One process. Round trips include Python JSON, pipes and full responses. "
                       "Emit ends at module bytes. No engine compilation or GPU dispatch. "
                       "Edit-to-target sums the two requests per sample before computing percentiles. "
                       "Peak RSS is Linux VmHWM for the compiler process when available.",
    })
    text = json.dumps(result, indent=2) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text)
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
