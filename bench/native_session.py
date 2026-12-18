#!/usr/bin/env python3
"""Conformance and optional timing for the installed native JSON-lines compiler.

No compiler or linker executable is needed. Timing measures client/API round
trips, including JSON and pipes. First JIT calls run after checking a source in
a fresh process. Warm samples require a hit on the exact same backend artifact.
"""
import argparse
import base64
from contextlib import contextmanager
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import re
import selectors
import shutil
import statistics
import struct
import subprocess
import tempfile
import time

from sandbox import library_mounts

BACKENDS = ("cranelift", "llvm")
TARGETS = {"aarch64-unknown-linux-gnu": 183, "x86_64-unknown-linux-gnu": 62}
MAX_REPLY = 16 * 1024 * 1024
TIMEOUT = 45
HEX64 = re.compile(r"[0-9a-f]{64}\Z")


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def fixture_dir():
    for parent in Path(__file__).resolve().parents:
        directory = parent / "bench" / "fixtures"
        if (directory / "numeric.expected.json").is_file():
            return directory
    raise RuntimeError("Cannot find bench/fixtures/numeric.*. Supply --fixtures.")


def load_fixtures(path):
    raw_source = (path / "numeric.viz").read_bytes()
    raw_cases = (path / "numeric.json").read_bytes()
    expected = json.loads((path / "numeric.expected.json").read_bytes())
    ids = {"source_sha256": digest(raw_source), "cases_sha256": digest(raw_cases)}
    require(all(ids[k] == expected[k] for k in ids), "Numeric fixtures differ from their frozen receipt")
    cases = json.loads(raw_cases)
    require(set(cases) == set(expected["artifacts"]), "Missing numeric definitions")
    return raw_source.decode("utf8"), cases, ids


def no_tools_environment(work):
    return {"PATH": str(work / "empty-path"), "HOME": str(work), "LC_ALL": "C"}


def isolated(binary, work, without_llvm=False):
    wrapper = shutil.which("bwrap")
    require(wrapper and platform.system() == "Linux", "--isolate needs Linux and bubblewrap")
    command = [
        wrapper, "--unshare-all", "--die-with-parent", "--clearenv",
        "--ro-bind", str(binary), "/bin/viz", "--bind", str(work), "/work",
        "--chdir", "/work", "--setenv", "PATH", "/bin", "--setenv", "HOME", "/work",
        "--setenv", "LC_ALL", "C", "--dev", "/dev",
    ]
    for path in library_mounts(binary, without_llvm):
        command.extend(["--ro-bind", path, path])
    return [*command, "/bin/viz"]


class Client:
    def __init__(self, proc):
        self.proc = proc
        self.reader = selectors.DefaultSelector()
        self.reader.register(proc.stdout, selectors.EVENT_READ)
        self.pending = bytearray()
        self.elapsed_ms = 0.0

    def request(self, *, error=None, **message):
        context = "/".join(str(message[k]) for k in ("op", "backend", "name") if k in message)
        start = time.perf_counter_ns()
        self.proc.stdin.write((json.dumps(message, separators=(",", ":"), allow_nan=False) + "\n").encode())
        self.proc.stdin.flush()
        deadline = time.monotonic() + TIMEOUT
        while (end := self.pending.find(b"\n")) < 0:
            remaining = deadline - time.monotonic()
            require(remaining > 0 and self.reader.select(remaining), f"Timed out on {context}")
            chunk = os.read(self.proc.stdout.fileno(), 65536)
            require(chunk, f"Unexpected end of session on {context}")
            self.pending.extend(chunk)
            require(len(self.pending) <= MAX_REPLY, f"Oversize reply on {context}")
        reply = json.loads(self.pending[:end])
        del self.pending[:end + 1]
        self.elapsed_ms = (time.perf_counter_ns() - start) / 1e6
        expected = "ok" if error is None else "error"
        require(isinstance(reply, dict) and set(reply) == {expected}, f"Unexpected reply on {context}: {reply}")
        value = reply[expected]
        if error is not None:
            require(isinstance(value, dict) and isinstance(value.get("code"), str), f"Missing diagnostic on {context}")
            if error is not True:
                require(value["code"] == error, f"Expected {error} on {context}, got {value}")
        return value

    def close(self):
        self.proc.stdin.close()
        require(not self.pending, "Unrequested JSONL replies")
        require(self.reader.select(TIMEOUT), "Session did not exit after stdin closed")
        require(os.read(self.proc.stdout.fileno(), 1) == b"", "Unexpected bytes after final reply")
        require(self.proc.wait(timeout=TIMEOUT) == 0, "Session did not exit cleanly")


@contextmanager
def client(command, work):
    with tempfile.TemporaryFile() as log, subprocess.Popen(
        [*command, "session"], cwd=work, env=no_tools_environment(work),
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log,
    ) as proc:
        session = Client(proc)
        try:
            yield session
            session.close()
        except Exception as error:
            if proc.poll() is None:
                proc.kill()
            proc.wait(timeout=TIMEOUT)
            log.seek(max(0, log.tell() - 4096))
            detail = log.read().decode(errors="replace").strip()
            raise RuntimeError(f"{error}\n{detail}" if detail else str(error)) from error
        finally:
            session.reader.close()


def bits(value):
    return struct.pack(">d", float(value)).hex()


def verify_cache(reply, hit, key=None):
    cache = reply.get("cache", {})
    require(isinstance(cache.get("key"), str) and HEX64.fullmatch(cache["key"]), "Missing artifact cache key")
    require(cache.get("hit") is hit, "Unexpected artifact cache state")
    if key is not None:
        require(cache["key"] == key, "Incorrect cached native artifact")
    if hit:
        require("compilation" in reply and reply["compilation"] is None, "Cache hit recompiled native code")
    else:
        timing = reply.get("compilation")
        require(isinstance(timing, dict) and timing.get("total_ns", 0) > 0 and timing.get("stages_ns"),
                "Cache miss omitted compilation timings")
    return cache["key"]


def check_native(reply, expected_bits, hit, key=None):
    result = reply.get("result")
    require(type(result) in (int, float) and math.isfinite(result), "Expected finite JIT result")
    require(reply.get("bits") == bits(result) == expected_bits, f"Wrong exact JIT result: {reply}")
    require(isinstance(reply.get("backend"), dict) and reply["backend"], "Missing backend metadata")
    return verify_cache(reply, hit, key)


def verify_elf(reply, target):
    require(isinstance(reply.get("backend"), dict) and reply["backend"], "Missing object backend metadata")
    artifact = base64.b64decode(reply["object_base64"], validate=True)
    require(reply.get("bytes") == len(artifact), "Wrong raw-object length")
    require(reply.get("sha256") == digest(artifact), "Wrong raw-object hash")
    require(len(artifact) >= 64 and artifact[:7] == b"\x7fELF\x02\x01\x01",
            "Expected 64-bit little-endian ELF")
    kind, machine = struct.unpack_from("<HH", artifact, 16)
    require(kind == 1 and machine == TARGETS[target], "Wrong ELF relocatable target")
    section_offset, = struct.unpack_from("<Q", artifact, 40)
    entry_size, section_count = struct.unpack_from("<HH", artifact, 58)
    require(entry_size == 64 and section_count > 0 and
            section_offset + entry_size * section_count <= len(artifact), "Invalid ELF section table")
    sections = [struct.unpack_from("<IIQQQQIIQQ", artifact, section_offset + i * entry_size)
                for i in range(section_count)]

    def section_data(index):
        _, _, _, _, offset, length, *_ = sections[index]
        require(offset + length <= len(artifact), "ELF section extends beyond the artifact")
        return artifact[offset:offset + length]

    exported = 0
    for index, (_, section_type, _, _, _, _, strings, _, _, stride) in enumerate(sections):
        if section_type != 2:  # SHT_SYMTAB
            continue
        require(strings < len(sections) and sections[strings][1] == 3 and stride == 24,
                "Invalid ELF symbol table")
        names, symbols = section_data(strings), section_data(index)
        require(len(symbols) % stride == 0, "Truncated ELF symbol")
        for name, kind, visibility, section, _, _ in struct.iter_unpack("<IBBHQQ", symbols):
            require(name < len(names), "ELF symbol name outside string table")
            end = names.find(b"\0", name)
            require(end >= 0, "Unterminated ELF symbol name")
            if names[name:end] == b"viz_entry":
                require(kind == 0x12 and visibility & 3 == 0 and 0 < section < len(sections),
                        "Expected a visible defined global viz_entry function")
                exported += 1
    require(exported == 1, "Expected a single exported viz_entry")
    return {"bytes": len(artifact), "sha256": reply["sha256"], "machine": machine}


def conformance(command, work, source, cases, backends):
    objects, backend_metadata, cache_keys = {}, {}, {}
    with client(command, work) as session:
        checked = session.request(op="check", source=source, canonical=True)
        original = checked["program"]
        again = session.request(op="check", source=checked["canonical"])
        require(again["program"] == original, "Check canonicalization changed the program")
        for backend in backends:
            backend_metadata[backend] = {}
            keys = cache_keys[backend] = {}
            for name, trials in cases.items():
                request = {"program": original, "name": name}
                compiled = False
                for argv, expected in trials:
                    values = list(map(float, argv))
                    if expected.startswith("E_"):
                        diagnostic = session.request(op="ir", args=values, error=expected, **request)
                        native = session.request(op="jit", args=values, backend=backend, error=expected, **request)
                        require(native == diagnostic, f"Native diagnostic differs from IR: {backend}/{name}")
                    else:
                        expect = bits(expected)
                        interpreted = session.request(op="ir", args=values, **request)
                        require(bits(interpreted) == expect, f"IR differs from frozen result: {name}")
                        native = session.request(op="jit", args=values, backend=backend, **request)
                        keys[name] = check_native(native, expect, hit=compiled, key=keys.get(name))
                        backend_metadata[backend].setdefault(name, native["backend"])
                    # A runtime guard can fail after successfully caching code.
                    compiled = True

        argv = [2.0, 1.25, 0.5]
        unrelated = session.request(op="check", source=source+"\nfn untouched(x:f64)->f64{x}\n")
        related_source = source.replace("value * gain + bias", "value * gain - bias")
        require(related_source != source, "Expected an editable affine expression")
        related = session.request(op="check", source=related_source)
        require(checked["definitions"]["affine"]["id"] == unrelated["definitions"]["affine"]["id"]
                != related["definitions"]["affine"]["id"], "Wrong dependency invalidation")
        require(len({original, unrelated["program"], related["program"]}) == 3, "Wrong program handles")
        session.request(op="check", source=source.replace("value * gain + bias", "value + true"), error="E_TYPE")
        outside = session.request(op="check", source=source+"\nfn outside(x:f64)->f64{sqrt(x)}\n")
        subset = session.request(op="ir", program=outside["program"], name="outside", error="E_IR_SUBSET")
        for backend in backends:
            request = {"op": "jit", "backend": backend, "name": "affine"}
            exact = cache_keys[backend]["affine"]
            check_native(session.request(**request, program=unrelated["program"], args=argv), bits(3), True, exact)
            revised = check_native(session.request(**request, program=related["program"], args=argv), bits(2), False)
            require(exact != revised, "Changed implementation kept a stale native key")
            check_native(session.request(**request, program=related["program"], args=argv), bits(2), True, revised)
            session.request(**request, program=original, args=[1], error="E_ARG")
            session.request(**request, program=original, args=["NaN", 1, 0], error="E_REQUEST")
            session.request(**request, program=original, args=argv, extra=True, error="E_REQUEST")
            session.request(**request, program="0" * 64, args=argv, error="E_SESSION")
            session.request(op="jit", backend=backend, name="missing", program=original, args=argv, error="E_UNKNOWN")
            session.request(op="object", backend=backend, name="affine", program=original,
                            target="wasm32-unknown-unknown", error="E_TARGET")
            unsupported = {"backend":backend, "name":"outside", "program":outside["program"], "error":"E_IR_SUBSET"}
            require(session.request(op="jit", args=[4.0], **unsupported) == subset, "JIT subset diagnostic differs")
            require(session.request(op="object", target="aarch64-unknown-linux-gnu", **unsupported) == subset,
                    "AOT subset diagnostic differs")
            check_native(session.request(**request, program=original, args=argv), bits(3), True, exact)

        session.request(op="jit", backend="unknown", name="affine", program=original, args=argv, error="E_REQUEST")
        if len(backends) > 1:
            for name in cases:
                require(len({cache_keys[backend][name] for backend in backends}) == len(backends),
                        f"Aliased backend artifacts for {name}")

        for backend in backends:
            objects[backend] = {}
            for target in TARGETS:
                objects[backend][target] = {}
                for name in cases:
                    request = {"op": "object", "program": original, "backend": backend, "name": name, "target": target}
                    receipt = session.request(**request)
                    artifact = verify_elf(receipt, target)
                    key = verify_cache(receipt, False)
                    repeat = session.request(**request)
                    verify_cache(repeat, True, key)
                    require(repeat["object_base64"] == receipt["object_base64"] and verify_elf(repeat, target) == artifact,
                            "Repeated AOT request changed bytes")
                    objects[backend][target][name] = artifact

    # These are real accepted IDs from an earlier process. A new process
    # cannot use them before it checks the source itself.
    with client(command, work) as session:
        for backend in backends:
            session.request(op="jit", program=original, name="affine", backend=backend, args=[2, 1.25, .5], error="E_SESSION")
            session.request(op="object", program=original, name="affine", backend=backend,
                            target="aarch64-unknown-linux-gnu", error="E_SESSION")
    return {
        "checker": checked["checker"], "cases_per_backend": sum(map(len, cases.values())),
        "backend_metadata": backend_metadata, "objects": objects,
    }


def missing_llvm(command, work, source):
    """A build with both generators on a system without libLLVM: checking and
    Cranelift keep working, and every llvm request fails with one reason."""
    argv = [2.0, 1.25, 0.5]
    reasons = []
    with client(command, work) as session:
        program = session.request(op="check", source=source)["program"]
        request = {"program": program, "name": "affine", "backend": "llvm"}
        # The second round reads the load failure the first one kept.
        for _ in range(2):
            reasons.append(session.request(op="jit", args=argv, error="E_NATIVE_UNAVAILABLE", **request))
            reasons.append(session.request(op="object", target="aarch64-unknown-linux-gnu",
                                           error="E_NATIVE_UNAVAILABLE", **request))
        check_native(session.request(op="jit", program=program, name="affine", backend="cranelift", args=argv),
                     bits(3), False)
    messages = {reason["message"] for reason in reasons}
    require(len(messages) == 1 and "libLLVM.so.19.1" in next(iter(messages)), f"Unclear llvm reasons: {messages}")

    def cli(*args):
        return subprocess.run([*command, *args], cwd=work, env=no_tools_environment(work),
                              capture_output=True, timeout=TIMEOUT)

    (work / "numeric.viz").write_text(source, encoding="utf8")
    try:
        support = cli("capabilities")
        require(support.returncode == 0, support.stderr.decode(errors="replace"))
        generators = [g["backend"] for g in json.loads(support.stdout)["native"]["generators"]]
        require(generators == ["cranelift"], f"Capabilities listed {generators}")
        jit = cli("jit", "cranelift", "numeric.viz", "affine", json.dumps(argv))
        require(jit.returncode == 0 and json.loads(jit.stdout)["bits"] == bits(3), "CLI Cranelift JIT failed")
        for args in (["jit", "llvm", "numeric.viz", "affine", json.dumps(argv)],
                     ["object", "llvm", "numeric.viz", "affine", "aarch64-unknown-linux-gnu", "llvm.o"]):
            out = cli(*args)
            require(out.returncode and not out.stdout, f"{args[0]} llvm did not fail")
            error = json.loads(out.stderr)
            require(error["code"] == "E_NATIVE_UNAVAILABLE" and error["message"] in messages,
                    f"{args[0]} llvm returned {error}")
        require(not (work / "llvm.o").exists(), "A failed llvm object request wrote a file")
    finally:
        (work / "numeric.viz").unlink()
    return {"generators": generators, "llvm_reason": next(iter(messages)), "cranelift_bits": bits(3)}


def summary(values):
    ordered = sorted(values)
    return {"raw": values, "p50": statistics.median(values),
            "p95": ordered[math.ceil(.95 * len(ordered)) - 1]}


def measure(command, work, source, backends, samples, cold_samples):
    raw = {backend: {"first_jit": [], "initial_check": [], "warm_jit": []} for backend in backends}
    warmups = min(8, samples)
    for repetition in range(cold_samples):
        for backend in backends if repetition % 2 == 0 else reversed(backends):
            with client(command, work) as session:
                check = session.request(op="check", source=source)
                raw[backend]["initial_check"].append(session.elapsed_ms)
                args = {"op": "jit", "program": check["program"], "name": "affine", "backend": backend}
                first = session.request(**args, args=[2.0, 1.25, .5])
                raw[backend]["first_jit"].append(session.elapsed_ms)
                key = check_native(first, bits(3), False)
                if repetition == 0:
                    for i in range(warmups + samples):
                        # Vary the input while exercising the same function and artifact.
                        value = 2.0 + i / 256
                        actual = session.request(**args, args=[value, 1.25, .5])
                        elapsed = session.elapsed_ms
                        check_native(actual, bits(value * 1.25 + .5), True, key)
                        if i >= warmups:
                            raw[backend]["warm_jit"].append(elapsed)
    return {backend: {name: summary(values) for name, values in lane.items()} for backend, lane in raw.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--fixtures", type=Path, help="Directory with the frozen numeric.* fixtures")
    parser.add_argument("--backend", action="append", choices=BACKENDS, help="Repeat to select both. Defaults to both.")
    parser.add_argument("--samples", type=int, default=0, help="Warm timing samples per backend. Zero runs correctness only.")
    parser.add_argument("--cold-samples", type=int, default=3, help="Fresh first-JIT timing sessions per backend when timing.")
    parser.add_argument("--isolate", action="store_true", help="Run correctness in Linux bubblewrap.")
    parser.add_argument("--without-llvm", action="store_true",
                        help="Run correctness in bubblewrap with only the executable's load-time libraries, minus "
                             "libLLVM. Conformance covers Cranelift; every llvm request must fail cleanly.")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if not 0 <= args.samples <= 2000 or not 1 <= args.cold_samples <= 20:
        parser.error("expected 0–2000 warm samples and 1–20 cold samples")
    binary = args.binary.resolve(strict=True)
    source, cases, fixture_ids = load_fixtures(args.fixtures or fixture_dir())
    backends = tuple(dict.fromkeys(args.backend or BACKENDS))
    if args.without_llvm:
        backends = tuple(backend for backend in backends if backend != "llvm")
        if not backends or args.samples:
            parser.error("--without-llvm checks Cranelift conformance and takes no timing samples")
    isolate = args.isolate or args.without_llvm
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        command = isolated(binary, work, args.without_llvm) if isolate else [str(binary)]
        validation = conformance(command, work, source, cases, backends)
        if args.without_llvm:
            validation["without_llvm"] = missing_llvm(command, work, source)
        timing = measure([str(binary)], work, source, backends, args.samples, args.cold_samples) if args.samples else None
        require(not list(work.iterdir()), "Session created files in its working directory")
    with binary.open("rb") as file:
        binary_sha256 = hashlib.file_digest(file, "sha256").hexdigest()
    output = {
        "schema": "viz-lang:native-session-bench@1",
        "system": platform.system(), "machine": platform.machine(), "client": platform.python_version(),
        "binary_sha256": binary_sha256, "fixtures": fixture_ids,
        "validation": "bubblewrap_without_llvm" if args.without_llvm else "bubblewrap" if isolate else "empty_path",
        "checks": validation, "timing_ms": timing,
        "warm_samples": args.samples, "cold_samples": args.cold_samples if args.samples else 0,
        "measurement": "First JIT requests include native artifact creation and invocation at the session boundary. "
                       "Warm requests reuse that artifact. Both include client JSON, pipes and full replies. "
                       "The preceding check is reported separately. Isolated correctness excludes timing.",
    }
    text = json.dumps(output, indent=2, allow_nan=False) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text, encoding="utf8")
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
