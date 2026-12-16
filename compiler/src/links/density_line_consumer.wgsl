// The selector's low five bits are the fixed index. Bit five selects a
// column. Rows increase upward and columns increase to the right.
struct Domain { low: vec4f, high: vec4f }
@group(0) @binding(0) var<storage, read> counters: array<u32>;
@group(0) @binding(1) var<storage, read_write> packed: array<vec4f>;
@group(0) @binding(2) var<storage, read> marks: array<vec4f>;
@group(0) @binding(3) var<storage, read> producer: Domain;
@group(0) @binding(4) var<storage, read_write> output: Domain;
@group(0) @binding(5) var<uniform> selector: u32;

const BINS: u32 = /*BINS*/u;
const CAP: u32 = /*CAP*/u;

fn cell(bin: u32) -> u32 {
    let index = selector % BINS;
    return select(index * BINS + bin, bin * BINS + index, selector >= BINS);
}

fn counts(bin: u32) -> vec2u {
    let position = cell(bin);
    return vec2u(counters[/*ALL*/u + position], counters[/*SELECTED*/u + position]);
}

@compute @workgroup_size(32)
fn pack_histogram(@builtin(local_invocation_index) bin: u32) {
    if bin >= arrayLength(&packed) { return; }
    if selector >= 2u * BINS || arrayLength(&counters) != /*WORDS*/u {
        packed[bin] = vec4f(0.0);
        return;
    }
    packed[bin] = vec4f(f32(bin), f32(BINS), vec2f(min(vec2u(CAP), counts(bin))));
}

@compute @workgroup_size(1)
fn guard_histogram() {
    if selector >= 2u * BINS || arrayLength(&counters) != /*WORDS*/u || arrayLength(&marks) != BINS {
        finish(0u, 2u);
        return;
    }
    let status = counters[/*STATUS*/u];
    if status == 2u {
        finish(0u, 3u);
        return;
    }
    if status != 0u || !producer_valid() {
        finish(0u, 1u);
        return;
    }
    var total = 0u;
    for (var bin = 0u; bin < BINS; bin++) {
        let count = counts(bin);
        if count.x > CAP || count.y > count.x {
            finish(0u, 2u);
            return;
        }
        total += count.x;
    }
    if total > CAP || f32(total) > producer.low.w {
        finish(0u, 2u);
        return;
    }
    if total == 0u {
        finish(0u, 0u);
        return;
    }
    validate_marks();
}
