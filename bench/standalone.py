#!/usr/bin/env python3
"""Verify a prebuilt viz distribution, then time fresh invocations without a Rust PATH.

--isolate uses Linux bubblewrap for the correctness checks only. Timings exclude
the isolation tool and any bootstrap build. No shell or build tool is invoked.
--without-llvm isolates with only the libraries the executable loads at start,
minus libLLVM, as on a system without LLVM installed.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
import time

from native import ROOT, summarize
from sandbox import library_mounts

FIXTURE = ROOT / "bench/fixtures"
SOURCE = "standalone.viz"
DATA = "standalone.json"
CASES = {
    "check": ["check", SOURCE],
    "interpret": ["run", SOURCE, "scale", "[2]"],
    "wasm": ["wasm", SOURCE, "scale", "scale.wasm"],
    "wgsl": ["wgsl", SOURCE, "scale"],
    "gpu_module": ["gpu", SOURCE, "scale", "launch.wasm"],
    "layout": ["plot", SOURCE, "profile", DATA],
    "web": ["web", SOURCE, "profile", DATA, "profile.html"],
}


def sha256(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def isolated(binary, work, without_llvm=False):
    wrapper = shutil.which("bwrap")
    require(wrapper and platform.system() == "Linux", "--isolate needs Linux and bubblewrap")
    command = [wrapper, "--unshare-all", "--die-with-parent", "--clearenv",
               "--ro-bind", str(binary), "/bin/viz", "--bind", str(work), "/work",
               "--chdir", "/work", "--setenv", "PATH", "/bin", "--setenv", "HOME", "/work",
               "--dev", "/dev"]
    for path in library_mounts(binary, without_llvm):
        command.extend(["--ro-bind", path, path])
    return [*command, "/bin/viz"]


def verify(command, work, env, cases):
    def invoke(args, code=None):
        out = subprocess.run(command + args, cwd=work, env=env, capture_output=True, timeout=60)
        if code is not None:
            require(out.returncode and not out.stdout, "Expected rejection for " + str(args))
            error = json.loads(out.stderr)
            require(error.get("code") == code, f"Expected {code}, got {error}")
            return error
        require(out.returncode == 0, f"{args} failed: {out.stderr.decode(errors='replace')[-500:]}")
        return out.stdout if args[0] == "wgsl" else json.loads(out.stdout)

    replies = {k: invoke(args) for k, args in cases.items()}
    extra = {}
    if "test_std" in replies:
        support, library = replies["capabilities"], replies["test_std"]
        require(support["format"] == "viz-lang:capabilities@1", "Unknown capabilities format")
        require(support["checker"] == library["checker"], "Library checker mismatch")
        require(support["session"]["installed_library_test"], "Installed check unavailable")
        require(support["rendering"]["browser"] == "webgpu" and
                not support["rendering"]["browser_fallback"], "Unexpected rendering policy")
        require(library["format"] == "viz-lang:std-test@1", "Unknown library format")
        require(library["rejected"] == "E_TYPE" and library["bin_cases"] == 3, "Boundary tests missing")
        require(library["definitions"] == library["charts"] + library["scalar_wasm"] and
                min(library["charts"], library["scalar_wasm"], library["webgpu_launch"]) > 0,
                "Incomplete library coverage")
        require(library["execution"] == {
            "interpreter": True, "solver": False, "wasm": False, "webgpu": False
        }, "Incorrect scope for installed check")
        extra = {"library": library, "capabilities_sha256": hashlib.sha256(
            json.dumps(support, sort_keys=True, separators=(",", ":")).encode()).hexdigest()}
    require(set(replies["check"]["checked"]) == {"scale", "profile", "guarded"}, "Wrong definitions")
    require(not replies["check"]["rust_imports"], "Unexpected Rust imports")
    require(replies["interpret"] == 3.0, "Wrong interpreter result")
    for key, name, target in [("wasm", "scale.wasm", "wasm32"), ("gpu_module", "launch.wasm", "wasm32-webgpu")]:
        artifact = (work / name).read_bytes()
        require(replies[key]["target"] == target and artifact[:8] == b"\0asm\x01\0\0\0", "Invalid " + name)
        require(replies[key]["bytes"] == len(artifact), "Incorrect artifact byte count")
    require(replies["wasm"]["id"] == replies["gpu_module"]["id"], "Kernel identity changed")
    require(b"@compute" in replies["wgsl"], "Missing WGSL entry point")
    require(replies["gpu_module"]["details"]["abi"]["precision"] == "f32", "GPU precision changed")
    require(replies["layout"]["geometry"]["hits"] == 3, "Unexpected number of layout points")
    if "web" in replies:
        page = work / "profile.html"
        require(replies["web"]["id"] == replies["layout"]["id"], "Chart identity changed")
        require(page.stat().st_size == replies["web"]["bytes"] and b"AGFzbQ" in page.read_bytes(),
                "Missing embedded WebAssembly")
    invoke(["run", SOURCE, "guarded", "[-1]"], "E_REQUIRES")
    require(invoke(["run", SOURCE, "guarded", "[0]"]) == 0, "Boundary rejected")
    invalid = "invalid.viz"
    (work / invalid).write_text("pub kernel scale(x:f64) -> f64 { x + true }\n")
    for op in [["check", invalid], ["wasm", invalid, "scale", "rejected.wasm"], ["wgsl", invalid, "scale"]]:
        require(invoke(op, "E_TYPE")["definition"] == "scale", "Missing rejection location")
    require(not (work / "rejected.wasm").exists(), "Rejection left a partial module")
    require(not (work / ".viz-lang").exists(), "File operation created a store")
    return {
        **extra,
        "function": replies["wasm"]["id"], "chart": replies["layout"]["id"],
        "runtime": replies.get("web", {}).get("runtime_id"),
        "wgsl_sha256": hashlib.sha256(replies["wgsl"]).hexdigest(),
        "artifacts": {p.name: {"bytes": p.stat().st_size, "sha256": sha256(p)}
                      for p in sorted(work.iterdir()) if p.suffix in {".wasm", ".html"}},
        "rejected": ["E_REQUIRES", "E_TYPE"],
    }


def sample_time(argv, env, work):
    start = time.perf_counter_ns()
    subprocess.run(argv, env=env, cwd=work, stdout=subprocess.DEVNULL, check=True)
    return (time.perf_counter_ns() - start) / 1e6


def memory_command():
    # wait4 on a Python child can retain the parent's pre-exec high water
    # mark. Have a small native time process fork the measured CLI instead.
    if platform.system() == "Linux":
        if tool := shutil.which("busybox"):
            available = subprocess.check_output([tool, "--list"], text=True).splitlines()
            if "time" in available:
                return [tool, "time"]
        if tool := shutil.which("time"):
            return [tool]
    return []


def sample_memory(timer, argv, env, work):
    sample = subprocess.run([*timer, "-f", "%M", *argv], env=env, cwd=work,
                            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, check=True)
    return int(sample.stderr.strip()) * 1024


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="prebuilt viz executable")
    parser.add_argument("--samples", type=int, default=21, help="0 verifies without timing")
    parser.add_argument("--isolate", action="store_true", help="require Linux filesystem isolation")
    parser.add_argument("--without-llvm", action="store_true",
                        help="isolate with only the executable's load-time libraries, minus libLLVM")
    parser.add_argument("--core-only", action="store_true", help="exclude HTML for the legacy pre-packaging baseline")
    parser.add_argument("--library", action="store_true",
                        help="also exercise installed capabilities and the full standard library")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--scratch", type=Path, default=ROOT / "target",
                        help="parent for temporary inputs and outputs, e.g. /dev/shm on Linux")
    parser.add_argument("--rss-samples", type=int, default=5,
                        help="separate Linux memory trials with BusyBox or GNU time")
    args = parser.parse_args()
    if not 0 <= args.samples <= 1000 or not 0 <= args.rss_samples <= 1000:
        parser.error("sample counts must be between 0 and 1000")
    binary = args.binary.resolve(strict=True)
    cases = {k: v for k, v in CASES.items() if k != "web" or not args.core_only}
    if args.library:
        cases.update(capabilities=["capabilities"], test_std=["test", "--std"])
    target = args.scratch.resolve()
    timer = memory_command() if args.samples and args.rss_samples else []
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target) as tmp:
        work = Path(tmp)
        for filename in [SOURCE, DATA]:
            shutil.copyfile(FIXTURE / filename, work / filename)
        env = {"HOME": str(work), "PATH": str(work / "empty-path"), "LC_ALL": "C"}
        isolate = args.isolate or args.without_llvm
        command = isolated(binary, work, args.without_llvm) if isolate else [str(binary)]
        checks = verify(command, work, env, cases)
        result = {
            "schema": "viz-lang:standalone@1", "machine": platform.machine(), "system": platform.system(),
            "binary_sha256": sha256(binary), "binary_bytes": binary.stat().st_size,
            "fixtures": {name: sha256(work / name) for name in [SOURCE, DATA]},
            "validation": "bubblewrap_without_llvm" if args.without_llvm else
                          "bubblewrap" if isolate else "empty_path",
            "verified_commands": list(cases), "verified": checks,
            "samples": args.samples, "warmups": 2 if args.samples else 0,
            "measurement": "Fresh processes with empty PATH. Includes startup and file I/O. Excludes build and isolation.",
            "scratch": "shared_memory" if target == Path("/dev/shm") else "filesystem",
            "memory_tool": Path(timer[0]).name if timer else None,
            "memory_samples": args.rss_samples if timer else 0, "results": {},
        }
        # Rotate the starting operation to reduce bias from clock and temperature drift.
        order = list(cases)
        timings = {k: [] for k in order}
        for i in range(-result["warmups"], args.samples):
            for key in order:
                sample = sample_time([str(binary), *cases[key]], env, work)
                if i >= 0:
                    timings[key].append(sample)
            order.append(order.pop(0))
        for key, values in timings.items():
            if not values:
                continue
            require(all(math.isfinite(x) and x > 0 for x in values), "Invalid measurement")
            rss = [sample_memory(timer, [str(binary), *cases[key]], env, work)
                   for _ in range(result["memory_samples"])]
            result["results"][key] = {"elapsed_ms": summarize(values),
                                      "peak_rss_bytes": summarize(rss) if rss else None}
    text = json.dumps(result, indent=2) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text)
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
