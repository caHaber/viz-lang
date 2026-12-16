// Shared resident linked-histogram transport. The only new buffers are
// N packed rows, N checked Project marks, and one 32-byte Trace Domain.
struct Domain { low: vec4f, high: vec4f }
@group(0) @binding(0) var<storage, read> counters: array<u32>;
@group(0) @binding(1) var<storage, read_write> packed: array<vec4f>;
@group(0) @binding(2) var<storage, read> marks: array<vec4f>;
@group(0) @binding(3) var<storage, read> producer: Domain;
@group(0) @binding(4) var<storage, read_write> output: Domain;

const BINS: u32 = /*BINS*/u;
const CAP: u32 = /*CAP*/u;

@compute @workgroup_size(128)
fn pack_histogram(@builtin(local_invocation_index) bin: u32) {
    if bin >= BINS || bin >= arrayLength(&packed) { return; }
    if arrayLength(&counters) != 4u + 2u * BINS {
        packed[bin] = vec4f(0.0);
        return;
    }
    // Each admitted count fits exactly in f32. A malformed larger word is
    // capped here and then rejected by the guard against the original words.
    packed[bin] = vec4f(
        f32(bin), f32(BINS),
        f32(min(CAP, counters[4u + bin])),
        f32(min(CAP, counters[4u + BINS + bin]))
    );
}
@compute @workgroup_size(1)
fn guard_histogram() {
    if !producer_valid() {
        finish(0u, 1u);
        return;
    }
    if arrayLength(&counters) != 4u + 2u * BINS || arrayLength(&marks) != BINS {
        finish(0u, 2u);
        return;
    }
    var total = 0u;
    var selected = 0u;
    var peak = 0u;
    for (var bin = 0u; bin < BINS; bin++) {
        let all = counters[4u + bin];
        let brushed = counters[4u + BINS + bin];
        if all > CAP || brushed > all {
            finish(0u, 2u);
            return;
        }
        total += all;
        selected += brushed;
        peak = max(peak, all);
    }
    // At most 128 capped counts are summed, so these checks cannot wrap.
    if total > CAP || total != counters[0] || selected != counters[1]
        || peak != counters[2] || counters[3] != 0u || f32(total) != producer.low.w {
        finish(0u, 2u);
        return;
    }
    if total == 0u {
        finish(0u, 0u);
        return;
    }
    validate_marks();
}
