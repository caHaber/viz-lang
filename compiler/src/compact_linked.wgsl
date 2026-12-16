struct Domain {
    low: vec4f,
    high: vec4f,
}
struct Arguments {
    dispatch: array<u32, 3>,
    draw: array<u32, 4>,
}
@group(0) @binding(0) var<storage,read> count: u32;
@group(0) @binding(1) var<storage,read> bounds: array<f32, 6>;
@group(0) @binding(2) var<storage,read> guard: u32;
@group(0) @binding(3) var<storage,read_write> domain: Domain;
@group(0) @binding(4) var<storage,read_write> arguments: Arguments;
fn update_linked(sparse: bool) {
    var low = vec3f(0.0);
    var high = vec3f(1.0);
    var status = guard;
    if count > 0u {
        let lo = vec3f(bounds[0], bounds[1], bounds[2]);
        let hi = vec3f(bounds[3], bounds[4], bounds[5]);
        // Match the ordinary linked draw ABI's expansion of constant axes.
        let delta = select(vec3f(0.0), max(vec3f(1.0), abs(lo) * 0.05), lo == hi);
        low = lo - delta;
        high = hi + delta;
        let span = high - low;
        let exponent = bitcast<vec3u>(span) & vec3u(0x7f800000u);
        if any(span<=vec3f(0.0)) || any(exponent==vec3u(0u)) || any(exponent==vec3u(0x7f800000u)) {
            status = max(status, 1u);
        }
    }
    let visible = select(0u, count, status == 0u);
    arguments.dispatch = array<u32, 3>(min((visible + 127u) / 128u, 256u), 1u, 1u);
    if sparse {
        arguments.draw = array<u32, 4>(6u, 2u * visible, 0u, 0u);
    } else {
        arguments.draw = array<u32, 4>(visible, 2u, 0u, 0u);
    }
    domain.low = vec4f(low, f32(count));
    domain.high = vec4f(high, f32(status));
}

@compute @workgroup_size(1)
fn prepare_linked() {
    update_linked(false);
}
@compute @workgroup_size(1)
fn prepare_linked_sparse() {
    update_linked(true);
}
