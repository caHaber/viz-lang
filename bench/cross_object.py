#!/usr/bin/env python3
"""Check the frozen numeric object ABI under x86-64 Linux user-mode emulation."""

import argparse
import json
import math
from pathlib import Path
import platform
import struct
import subprocess
import tempfile

from cpu_lab import BACKENDS, NAMES, ROOT, STATUS, elf_machine, f64_bits, read_fixtures, require, sha256

TRIPLE = "x86_64-unknown-linux-gnu"
SENTINEL = 0x3FBCDEF123456789
NONFINITE = (0x7FF8000000000000, 0x7FF0000000000000, 0xFFF0000000000000)
QEMU_CPU = "qemu64"
RECORD = struct.Struct("<QII")

# This entry point supplies SysV stack alignment and exits using the Linux x86-64
# syscall ABI. The compiler emits the same runner once and links it separately
# against each relocatable object. No x86-64 system headers or libc are needed.
RUNNER = r"""
typedef __UINT64_TYPE__ u64;
typedef __UINT32_TYPE__ u32;
typedef __SIZE_TYPE__ usize;

extern u32 viz_entry(const double *input, double *output);

struct result { u64 bits; u32 status; u32 reserved; };
_Static_assert(sizeof(struct result) == 16, "fixed little-endian record size");
_Static_assert(sizeof(double) == 8, "fixed binary64 argument size");
#include "cases.h"

static long write_stdout(const struct result *buffer, usize count) {
    long result;
    __asm__ volatile("syscall" : "=a"(result)
                     : "a"(1L), "D"(1L), "S"(buffer), "d"(count)
                     : "rcx", "r11", "memory");
    return result;
}

__attribute__((used))
static int run_cases(void) {
    struct result results[sizeof input_words / sizeof *input_words];
    for (usize i = 0; i < sizeof results / sizeof *results; ++i) {
        double args[3], output;
        __builtin_memcpy(args, input_words[i], sizeof args);
        const u64 sentinel = OUTPUT_SENTINEL;
        __builtin_memcpy(&output, &sentinel, sizeof output);
        results[i].status = viz_entry(args, &output);
        results[i].reserved = 0;
        __builtin_memcpy(&results[i].bits, &output, sizeof output);
    }
    return write_stdout(results, sizeof results) == sizeof results ? 0 : 1;
}

__asm__(".text\n"
        ".global _start\n"
        ".type _start,@function\n"
        "_start:\n"
        "andq $-16, %rsp\n"
        "call run_cases\n"
        "movl %eax, %edi\n"
        "movl $60, %eax\n"
        "syscall\n"
        ".size _start, .-_start\n");
"""


def run(command):
    try:
        result = subprocess.run(command, cwd=ROOT, check=True, capture_output=True, timeout=60)
    except subprocess.CalledProcessError as error:
        message = error.stderr.decode(errors="replace").strip()
        raise RuntimeError(f"{command[0]} exited {error.returncode}: {message}") from error
    return result.stdout


def rust_lld():
    sysroot = Path(run(["rustc", "--print", "sysroot"]).decode().strip())
    rust_host = next(line.split(": ", 1)[1] for line in
                     run(["rustc", "-vV"]).decode().splitlines() if line.startswith("host: "))
    return sysroot / "lib" / "rustlib" / rust_host / "bin" / "rust-lld"


def test_cases(name, fixtures):
    require(len(fixtures) == len(STATUS[name]), f"wrong frozen case count for {name}")
    for i, ((values, output), status) in enumerate(zip(fixtures, STATUS[name], strict=True)):
        require(len(values) == 3 and all(math.isfinite(float(v)) for v in values),
                f"invalid frozen inputs for {name}/{i}")
        if status:
            code = {("guarded", 21): "E_REQUIRES", ("guarded", 37): "E_ENSURES"}.get(
                (name, status), "E_TRAP")
            require(output == code, f"wrong frozen diagnostic for {name}/{i}")
            output = SENTINEL
        else:
            output = f64_bits(output)
        yield f"corpus-{i}", [f64_bits(v) for v in values], status, output
    for n, bits in enumerate(NONFINITE):
        for column in range(3):
            arguments = [f64_bits(1)] * 3
            arguments[column] = bits
            yield f"nonfinite-{n}-arg-{column + 1}", arguments, column + 1, SENTINEL
    yield "first-nonfinite-argument", [f64_bits(1), *NONFINITE[:2]], 2, SENTINEL


def runner_header(cases):
    rows = ["    {" + ", ".join(f"0x{arg:016x}ULL" for arg in bits) + "},"
            for _, bits, _, _ in cases]
    return "\n".join([f"#define OUTPUT_SENTINEL 0x{SENTINEL:016x}ULL",
                      "static const u64 input_words[][3] = {", *rows, "};", ""])


def query_version(tool, *arguments):
    return run([tool, *arguments]).decode().splitlines()[0]


def verify(args):
    source, cases, oracle_sha = read_fixtures()
    linker = args.linker or rust_lld()
    tool_versions = {"clang": query_version(args.clang, "--version"),
                     "linker": query_version(linker, "-flavor", "gnu", "--version"),
                     "qemu": query_version(args.qemu, "--version")}
    outcomes = []
    with tempfile.TemporaryDirectory(prefix="cross-object-", dir=ROOT / "target") as temp:
        directory = Path(temp)
        runner = directory / "runner.c"
        runner.write_text(RUNNER)
        for name in NAMES:
            expected = list(test_cases(name, cases[name]))
            (directory / "cases.h").write_text(runner_header(expected))
            runner_object = directory / "runner.o"
            run([args.clang, "--target=" + TRIPLE, "-std=c11", "-O2", "-ffreestanding",
                 "-fno-stack-protector", "-fno-pic", "-fno-pie", "-c", runner, "-o", runner_object])
            for backend in BACKENDS:
                object_file = directory / f"{name}-{backend}.o"
                executable = directory / f"{name}-{backend}"
                run([args.viz, "object", backend, source, name, TRIPLE, object_file])
                require(elf_machine(object_file) == 62, f"{name}/{backend} is not x86-64 ELF")
                run([linker, "-flavor", "gnu", "-m", "elf_x86_64", "-static", "-e", "_start",
                     runner_object, object_file, "-o", executable])
                observed = run([args.qemu, "-cpu", QEMU_CPU, executable])
                require(len(observed) == len(expected) * RECORD.size,
                        f"{name}/{backend} returned an incomplete result stream")
                checks = []
                for (label, _, expected_status, expected_bits), (bits, status, reserved) in zip(
                        expected, RECORD.iter_unpack(observed), strict=True):
                    require((status, bits, reserved) == (expected_status, expected_bits, 0),
                            f"{name}/{backend}/{label}: got status {status}, bits {bits:016x}; "
                            f"expected status {expected_status}, bits {expected_bits:016x}")
                    checks.append({"case": label, "status": status, "bits": f"{bits:016x}"})
                outcomes.append({"name": name, "backend": backend, "elf_machine": 62,
                                 "object_sha256": sha256(object_file),
                                 "executable_sha256": sha256(executable), "checks": checks})
    return {"schema": "viz-lang:cross-object@1", "target": TRIPLE, "host": platform.machine(),
            "tool_versions": tool_versions, "qemu_cpu": QEMU_CPU,
            "source_sha256": sha256(source), "cases_sha256": sha256(source.with_suffix(".json")),
            "oracle_sha256": oracle_sha, "emitter_sha256": sha256(args.viz),
            "scope": "Exact status and binary64 output checks under user-mode emulation. "
                     "Failure checks require unchanged sentinel bits. No timing is collected.",
            "results": outcomes}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--viz", type=Path, default=ROOT / "target/release/viz")
    parser.add_argument("--qemu", type=Path, default=ROOT / "target/x86-tools/usr/bin/qemu-x86_64")
    parser.add_argument("--clang", default="clang-19")
    parser.add_argument("--linker", type=Path)
    parser.add_argument("--out", type=Path, help="write the JSON report here")
    args = parser.parse_args()
    args.viz, args.qemu = args.viz.resolve(), args.qemu.resolve()
    if args.linker:
        args.linker = args.linker.resolve()
    try:
        report = json.dumps(verify(args), indent=2) + "\n"
        if args.out:
            args.out.write_text(report)
        else:
            print(report, end="")
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
        parser.exit(1, f"cross-object: {error}\n")


if __name__ == "__main__":
    main()
