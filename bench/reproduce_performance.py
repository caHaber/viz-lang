#!/usr/bin/env python3
"""Check and compare two portable matched scatter benchmark reports."""

import argparse
import functools
import hashlib
import json
import math
import re
import struct

CANVAS_PROTOCOL = "matched-canvas-scatter@1"
WEBGPU_PROTOCOL = "webgpu-canvas-scatter@1"
PROTOCOLS = {
    CANVAS_PROTOCOL: ("Canvas 2D", "renderer-then-two-animation-frames"),
    WEBGPU_PROTOCOL: (
        "WebGPU (viz), Canvas 2D (Vega)",
        "webgpu-queue-or-vega-renderer-then-two-animation-frames",
    ),
}
# bench/browser/compare.mjs writes this protocol: viz beside up to four
# libraries, one browser launch per system per round in rotating order, and a
# parity record per library and round. The harness's allowances hold here
# too: Plotly's WebGL dots fade at their edge, so their ink may differ from
# viz's by more, and Plotly reports positions rounded to hundredths of a pixel.
SCATTER_PROTOCOL = "matched-scatter@2"
LIBRARIES = ("vega", "echarts", "plotly", "chartjs")
PIGMENT_LIMITS = {"plotly": .2}
POSITION_TOLERANCES = {"plotly": .01}
GEOMETRY = dict(width=900, height=550, left=41, right=882, top=15, bottom=515, radius=2.25)
LABEL = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,79}")
SYSTEMS = ("viz", "vega")
STAGES = ("first", "recolor", "brush")
COLD = {
    "firstTotalReady": "totalReadyMs", "firstNodeCapture": "nodeCaptureMs",
    "init": "initMs", "firstRenderer": "rendererMs",
}
WARM = {
    "recolorReady": ("recolor", "readyMs"), "recolorRenderer": ("recolor", "rendererMs"),
    "brushReady": ("brush", "readyMs"), "brushRenderer": ("brush", "rendererMs"),
}


class Invalid(ValueError):
    def __init__(self, field, code):
        self.field = field
        self.code = code


def require(condition, field, code="invalid_metadata"):
    if not condition:
        raise Invalid(field, code)


def object_field(parent, key):
    value = parent.get(key) if isinstance(parent, dict) else None
    require(isinstance(value, dict), key)
    return value


def digest_field(parent, key):
    value = parent.get(key)
    require(isinstance(value, str) and re.fullmatch(r"[a-f0-9]{64}", value), key)
    return value


def text_field(parent, key):
    value = parent.get(key)
    require(isinstance(value, str) and 0 < len(value) <= 200, key)
    return value


def integer(value, low, high):
    return type(value) is int and low <= value <= high


def numeric(value, low, high):
    return type(value) in (int, float) and low <= value <= high


def fingerprint(value):
    encoded = json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)
    return hashlib.sha256(encoded.encode("ascii")).hexdigest()


@functools.lru_cache(maxsize=4)
def fixture_reference(rows):
    """Regenerate the protocol's deterministic binary32 x/y fixture."""
    data = bytearray(rows * 8)
    struct.pack_into("<ff", data, 8, 1, 1)
    state = 0xB49C8231
    for offset in range(16, rows * 8, 4):
        state ^= (state << 13) & 0xFFFFFFFF
        state ^= state >> 17
        state ^= (state << 5) & 0xFFFFFFFF
        struct.pack_into("<f", data, offset, (state & 1023) / 1024)
    selected = sum(0.125 <= x <= 0.375 for x, _ in struct.iter_unpack("<ff", data))
    return hashlib.sha256(data).hexdigest(), selected


def checked_fixture(report, largest):
    fixture = object_field(report, "fixture")
    rows = fixture.get("rows")
    require(integer(rows, 1501, largest), "fixture.rows")
    require(integer(fixture.get("bytes"), rows * 8, rows * 8), "fixture.bytes")
    require(fixture.get("encoding") == "little-endian interleaved f32 x,y", "fixture.encoding")
    for axis in ("xDomain", "yDomain"):
        domain = fixture.get(axis)
        require(domain == [0, 1] and all(type(x) in (int, float) for x in domain), "fixture." + axis)
    geometry = object_field(fixture, "geometry")
    require(geometry == GEOMETRY, "fixture.geometry")
    sha = digest_field(fixture, "sha256")
    expected_sha, selected = fixture_reference(rows)
    require(sha == expected_sha, "fixture.sha256", "fixture_identity_mismatch")
    return rows, sha, selected


def check_parity(value, round_number, system=None):
    """Check one round's parity; a current report keeps one per library."""
    require(isinstance(value, dict) and integer(value.get("round"), round_number, round_number),
            "parity.round", "parity_failed")
    limit = .1
    if system is not None:
        require(value.get("system") == system and value.get("against") == "viz",
                "parity.system", "parity_failed")
        limit = PIGMENT_LIMITS.get(system, .1)
    for stage in STAGES:
        stage_parity = value.get(stage)
        field = f"parity.{stage}"
        require(isinstance(stage_parity, dict), field, "parity_failed")
        nearby = stage_parity.get("nearbyForeground")
        pixels = GEOMETRY["width"] * GEOMETRY["height"]
        require(
            isinstance(nearby, list) and len(nearby) == 2
            and all(numeric(score, .995, 1) for score in nearby)
            and integer(stage_parity.get("foregroundUnionPixels"), int(pixels * .015) + 1, pixels)
            and numeric(stage_parity.get("rgbPigmentDelta"), 0, limit)
            and (system is None or numeric(stage_parity.get("pigmentLimit"), limit, limit))
            and numeric(stage_parity.get("rgbMeanAbsoluteError"), 0, 255)
            and numeric(stage_parity.get("foregroundIoU"), 0, 1),
            field, "parity_failed",
        )


def timing(record, name):
    value = record.get(name)
    require(numeric(value, 0, math.nextafter(math.inf, 0)), name, "completion_failed")
    return value


def check_timing(record):
    require(isinstance(record, dict), "sample", "completion_failed")
    require(timing(record, "rendererMs") <= timing(record, "readyMs"), "readyMs", "completion_failed")


def check_session(run, system, round_number, rows, samples, selected, current):
    require(isinstance(run, dict) and run.get("system") == system
            and integer(run.get("round"), round_number, round_number),
            "runs.order", "sample_count_or_order")
    validation = object_field(run, "validation")
    tolerance = POSITION_TOLERANCES.get(system, .0001) if current else .0001
    require(integer(validation.get("rows"), rows, rows)
            and integer(validation.get("selected"), selected, selected)
            and numeric(validation.get("maxDelta"), 0, tolerance)
            and (not current or numeric(validation.get("tolerance"), tolerance, tolerance)),
            "runs.validation", "parity_failed")
    images = object_field(run, "displayHashes")
    first_image = digest_field(images, "first")
    for stage in STAGES[1:]:
        require(digest_field(images, stage) != first_image, "displayHashes." + stage, "parity_failed")
    first = object_field(run, "first")
    check_timing(first)
    expected = timing(first, "initMs") + timing(first, "readyMs")
    require(timing(first, "totalReadyMs") == expected, "totalReadyMs", "completion_failed")
    timing(first, "nodeCaptureMs")
    warm = object_field(run, "warm")
    for stage in STAGES[1:]:
        records = warm.get(stage)
        require(isinstance(records, list) and len(records) == samples,
                "warm." + stage, "sample_count_or_order")
        for sample in records:
            check_timing(sample)
    return text_field(run, "browserVersion")


def summarize(values):
    ordered = sorted(values)
    return {
        "n": len(ordered),
        "p50Ms": ordered[math.ceil(len(ordered) * .5) - 1],
        "p95Ms": ordered[math.ceil(len(ordered) * .95) - 1],
    }


def checked_metrics(report, runs, systems):
    metrics = object_field(report, "metrics")
    measured = {}
    for system in systems:
        sessions = [run for run in runs if run["system"] == system]
        raw = {metric: [run["first"][key] for run in sessions] for metric, key in COLD.items()}
        raw.update({metric: [sample[key] for run in sessions for sample in run["warm"][phase]]
                    for metric, (phase, key) in WARM.items()})
        measured[system] = {}
        for name, values in raw.items():
            observed = summarize(values)
            reported = object_field(object_field(metrics, system), name)
            samples = reported.get("rawMs")
            require(isinstance(samples, list) and len(samples) == len(values)
                    and all(numeric(x, 0, math.nextafter(math.inf, 0)) for x in samples)
                    and samples == values and integer(reported.get("n"), len(values), len(values)),
                    f"metrics.{system}.{name}", "sample_count_or_order")
            require(all(numeric(reported.get(key), value, value) for key, value in observed.items()),
                    f"metrics.{system}.{name}", "invalid_aggregate")
            measured[system][name] = observed
    return measured


def check_report(report):
    require(isinstance(report, dict) and integer(report.get("schemaVersion"), 1, 2)
            and isinstance(report.get("reproduction"), dict), "reproduction", "unsupported_report")
    current = report["schemaVersion"] == 2
    reproduction = report["reproduction"]
    protocol = reproduction.get("protocol")
    require(protocol == SCATTER_PROTOCOL if current else isinstance(protocol, str) and protocol in PROTOCOLS,
            "reproduction.protocol", "unsupported_report")
    environment = object_field(report, "environment")
    if current:
        systems = reproduction.get("systems")
        require(isinstance(systems, list) and "viz" in systems and len(set(systems)) == len(systems)
                and all(system == "viz" or system in LIBRARIES for system in systems),
                "reproduction.systems")
        systems = tuple(systems)
        completion = reproduction.get("completion")
        require(isinstance(completion, dict) and set(completion) == set(systems)
                and all(isinstance(text, str) and len(text) <= 200
                        and text.endswith(", then two animation frames") for text in completion.values()),
                "reproduction.completion", "completion_failed")
        renderer = environment.get("renderer")
        require(isinstance(renderer, dict) and set(renderer) == set(systems) and renderer["viz"] == "WebGPU"
                and all(isinstance(text, str) and 0 < len(text) <= 200 for text in renderer.values()),
                "environment.renderer")
    else:
        systems = SYSTEMS
        renderer, completion = PROTOCOLS[protocol]
        require(reproduction.get("completion") == completion, "reproduction.completion", "completion_failed")
        require(environment.get("renderer") == renderer, "environment.renderer")
    libraries = [system for system in systems if system != "viz"]
    transport = reproduction.get("transport")
    require(transport in ("rows", "typed"), "reproduction.transport")
    rows, data_sha, selected = checked_fixture(report, 1048576 if current else 50000)
    workload = {
        "protocol": protocol, "transport": transport, "rows": rows, "fixtureSha256": data_sha,
        **{key: digest_field(reproduction, key)
           for key in ("harnessSha256", "workloadSha256", "documentSha256")},
        **({"systems": list(systems)} if current else {}),
    }
    require(numeric(environment.get("devicePixelRatio"), 1, 1), "environment.devicePixelRatio")
    measurement = {"renderer": renderer, "devicePixelRatio": 1, "completion": completion}
    for key, low, high in (("rounds", 1, 20), ("samples", 2, 100), ("warmup", 0, 30)):
        value = report.get(key)
        require(integer(value, low, high), key, "sample_count_or_order")
        measurement[key] = value
    rounds, samples = measurement["rounds"], measurement["samples"]
    # Each round starts one system later; with two systems this alternates.
    count = len(systems)
    order = [[systems[(j + i) % count] for j in range(count)] for i in range(rounds)]
    require(report.get("order") == order, "order", "sample_count_or_order")
    measurement["order"] = order
    runs, parity = report.get("runs"), report.get("parity")
    require(isinstance(runs, list) and len(runs) == rounds * count, "runs", "sample_count_or_order")
    per_round = len(libraries) if current else 1
    require(isinstance(parity, list) and len(parity) == rounds * per_round, "parity", "parity_failed")
    browsers = set()
    for i, round_systems in enumerate(order):
        if current:
            for k, library in enumerate(libraries):
                check_parity(parity[i * per_round + k], i + 1, library)
        else:
            check_parity(parity[i], i + 1)
        for j, system in enumerate(round_systems):
            browsers.add(check_session(runs[i * count + j], system, i + 1, rows, samples, selected, current))
    require(len(browsers) == 1, "runs.browserVersion", "mixed_browser_versions")
    overrides = object_field(environment, "overrides")
    args, headful = overrides.get("args"), overrides.get("headful")
    require(isinstance(args, list) and all(isinstance(arg, str) for arg in args), "environment.overrides.args")
    require(type(headful) is bool, "environment.overrides.headful")
    entries = object_field(report, "systems")
    viz = object_field(entries, "viz")
    toolchain = {
        "browserVersion": browsers.pop(), "node": text_field(environment, "node"),
        "headful": headful, "browserArgs": args,
    }
    if current:
        toolchain.update(engineSha256=digest_field(object_field(viz, "engine"), "sha256"),
                         wasmSha256=digest_field(object_field(viz, "wasm"), "sha256"))
        for library in libraries:
            entry = object_field(entries, library)
            toolchain[library + "Version"] = text_field(entry, "version")
            toolchain[library + "BundleSha256"] = digest_field(object_field(entry, "bundle"), "sha256")
    else:
        vega = object_field(entries, "vega")
        toolchain.update(engineSha256=digest_field(viz, "engineSha256"), wasmSha256=digest_field(viz, "wasmSha256"),
                         vegaVersion=text_field(vega, "version"), vegaBundleSha256=digest_field(vega, "bundleSha256"))
    adapter_class = None
    if current or protocol == WEBGPU_PROTOCOL:
        chart = object_field(viz, "chart")
        require(chart.get("name") == "scatter", "systems.viz.chart.name")
        workload["chart"] = {
            "name": "scatter", "checker": digest_field(chart, "checker"),
            "definition": digest_field(chart, "definition"),
        }
        adapter = object_field(environment, "adapter")
        require(all(isinstance(adapter.get(key), str) and len(adapter[key]) <= 200
                    for key in ("vendor", "architecture", "device", "description"))
                and type(adapter.get("software")) is bool, "environment.adapter")
        adapter_class = "software" if adapter["software"] else "hardware"
        for run in runs:
            if run["system"] == "viz":
                require(run.get("adapter") == adapter, "runs.adapter", "mixed_adapters")
                require(run.get("identity") == chart, "runs.identity", "chart_identity_mismatch")
            else:
                require(run.get("adapter") is None and run.get("identity") is None,
                        "runs.adapter")
    return {
        "workload": workload, "toolchain": toolchain, "measurement": measurement,
        "selected": selected, "metrics": checked_metrics(report, runs, systems),
        "adapter_class": adapter_class,
    }


def unique_object(fields):
    result = {}
    for key, value in fields:
        require(key not in result, "report", "invalid_json")
        result[key] = value
    return result


def invalid_constant(_):
    raise Invalid("report", "invalid_json")


def load_report(path):
    try:
        with open(path, "rb") as stream:
            limit = 16 * 1024 * 1024
            data = stream.read(limit + 1)
    except (OSError, ValueError):
        raise Invalid("report", "unreadable_report") from None
    require(len(data) <= limit, "report", "report_too_large")
    try:
        parsed = json.loads(data, object_pairs_hook=unique_object, parse_constant=invalid_constant)
    except Invalid:
        raise
    except (ValueError, RecursionError):
        raise Invalid("report", "invalid_json") from None
    return check_report(parsed)


def compare(left, right):
    if left["workload"]["protocol"] != right["workload"]["protocol"]:
        return [{"side": "pair", "code": "metadata_mismatch", "field": "workload.protocol"}]
    reasons = []
    for section in ("workload", "measurement", "toolchain"):
        # Reports timing different libraries carry different toolchain keys.
        keys = [*left[section], *(key for key in right[section] if key not in left[section])]
        for key in keys:
            if left[section].get(key) != right[section].get(key):
                reasons.append({"side": "pair", "code": "metadata_mismatch", "field": f"{section}.{key}"})
    return reasons


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("left")
    parser.add_argument("right")
    for side in ("left", "right"):
        for label in ("machine", "adapter"):
            parser.add_argument(f"--{side}-{label}", required=True)
    parser.add_argument("--independent-hosts", action="store_true", help="record caller attestation")
    arguments = parser.parse_args(argv)
    reasons, reports, labels = [], {}, {}
    for side in ("left", "right"):
        labels[side] = {label: getattr(arguments, f"{side}_{label}") for label in ("machine", "adapter")}
        for label, value in labels[side].items():
            if not LABEL.fullmatch(value):
                reasons.append({"side": side, "code": "invalid_label", "field": label})
        try:
            reports[side] = load_report(getattr(arguments, side))
        except Invalid as error:
            reasons.append({"side": side, "code": error.code, "field": error.field})
    if arguments.independent_hosts and labels["left"]["machine"] == labels["right"]["machine"]:
        reasons.append({"side": "pair", "code": "duplicate_host_label", "field": "machine"})
    if len(reports) == 2:
        reasons.extend(compare(reports["left"], reports["right"]))
    if reasons:
        print(json.dumps({"status": "non_comparable", "reasons": reasons}, indent=2))
        return 1
    print(json.dumps({
        "status": "matched",
        "protocol": reports["left"]["workload"]["protocol"],
        "independent_hosts": {"caller_attested": arguments.independent_hosts, "verified": False},
        "fingerprints": {section: fingerprint(reports["left"][section])
                         for section in ("workload", "toolchain", "measurement")},
        "workload": reports["left"]["workload"],
        "measurement": reports["left"]["measurement"],
        "selected_rows": reports["left"]["selected"],
        "observations": {
            side: {
                **labels[side], "metrics": reports[side]["metrics"],
                **({"reported_adapter_class": reports[side]["adapter_class"]}
                   if reports[side]["adapter_class"] else {}),
            } for side in ("left", "right")
        },
    }, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
