struct Domain { low: vec4f, high: vec4f }
struct Selector {
    // x, y, z and varying axis.
    voxel: vec4u,
    range: vec4f,
}
@group(0) @binding(0) var grid: texture_3d<f32>;
@group(0) @binding(1) var<uniform> selector: Selector;
@group(0) @binding(2) var<storage,read> centres: array<f32>;
@group(0) @binding(3) var<storage,read_write> marks: array<vec4f>;
@group(0) @binding(4) var<storage,read_write> raw: array<u32>;
@group(0) @binding(5) var<storage,read_write> domain: Domain;
var<workgroup> guard: atomic<u32>;

// Scale tiny f32 words before subtraction, without arithmetic on subnormals.
fn scaled(value: u32, tiny: bool) -> f32 {
    if !tiny { return bitcast<f32>(value); }
    let exponent = (value >> 23u) & 255u;
    let mantissa = (value & 0x7fffffu) | select(0u, 0x800000u, exponent != 0u);
    let n = f32(mantissa) * exp2(f32(max(1u, exponent) - 1u));
    return select(n, -n, (value & 0x80000000u) != 0u);
}

fn ordered(bits: u32) -> u32 {
    return select(bits | 0x80000000u, ~bits, (bits & 0x80000000u) != 0u);
}

@compute @workgroup_size(64)
fn sample_column(@builtin(local_invocation_index) lane: u32) {
    let size = textureDimensions(grid, 0);
    let axis = min(2u, selector.voxel.w);
    let count = size[axis];
    let offset = array<u32,3>(0u, size.x, size.x + size.y)[axis];
    let valid = selector.voxel.w == axis && all(selector.voxel.xyz < size)
        && all(size >= vec3u(2)) && all(size <= vec3u(128))
        && arrayLength(&centres) == size.x + size.y + size.z
        && arrayLength(&marks) == max(size.x, max(size.y, size.z))
        && arrayLength(&raw) == arrayLength(&marks);
    let range = bitcast<vec2u>(selector.range.xy);
    let tiny = all((range & vec2u(0x7fffffffu)) < vec2u(0x21800000u));
    let lo = scaled(range.x, tiny);
    let hi = scaled(range.y, tiny);
    if valid {
        for (var i = lane; i < count; i += 64u) {
            var voxel = selector.voxel.xyz;
            voxel[axis] = i;
            let bits = bitcast<u32>(textureLoad(grid, vec3i(voxel), 0).r);
            if (bits & 0x7fffffffu) > bitcast<u32>(1e18f)
                || ordered(bits) < ordered(range.x) || ordered(bits) > ordered(range.y) {
                atomicOr(&guard, 1u);
            } else {
                let value = scaled(bits, tiny);
                var y = 0.5;
                if hi > lo { y = clamp((value - lo) / (hi - lo), 0.0, 1.0); }
                raw[i] = bits;
                marks[i] = vec4f(centres[offset + i], y, 0.0, 1.0);
            }
        }
    }
    workgroupBarrier();
    if lane == 0u {
        let failed = !valid || atomicLoad(&guard) != 0u;
        domain.low = vec4f(0.0, 0.0, 0.0, select(f32(count), 0.0, failed));
        domain.high = vec4f(1.0, 1.0, 1.0, select(0.0, 1.0, failed));
    }
}
