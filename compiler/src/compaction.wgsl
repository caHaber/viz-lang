struct Selection {
    lo: vec4u,
    hi: vec4u,
}
@group(0) @binding(0) var<storage, read> src: array<vec4u>;
@group(0) @binding(1) var<storage, read_write> offsets: array<u32>;
@group(0) @binding(2) var<uniform> selection: Selection;
@group(0) @binding(3) var<storage, read_write> compacted: array<vec4u>;
@group(0) @binding(4) var<storage, read_write> selected_count: u32;
@group(0) @binding(5) var<storage, read_write> indirect: array<u32, 3>;
@group(0) @binding(6) var<storage, read_write> bounds: array<atomic<u32>, 6>;
@group(0) @binding(7) var<storage, read_write> projection_guard: atomic<u32>;
@group(0) @binding(8) var<storage, read_write> source_index: array<u32>;

var<workgroup> block_count: atomic<u32>;
var<workgroup> scan: array<u32, 128>;
var<workgroup> local_bounds: array<atomic<u32>, 6>;

// Map finite IEEE-754 bit patterns to ascending unsigned keys. Use integer
// operations so closed comparisons and copied rows preserve subnormals.
fn ordered(bits: u32) -> u32 {
    return select(bits ^ 0x80000000u, ~bits, (bits & 0x80000000u) != 0u);
}

fn comparison_key(bits: u32) -> u32 {
    // Treat negative zero and positive zero as equal for selection.
    return ordered(select(bits, 0u, (bits & 0x7fffffffu) == 0u));
}

// The host admits finite selected-axis bounds in [-256, 256] with
// positive widths after snapping. The closed XYZ box is tested first, so
// the same bounds prove these conversions, products and divisions safe.
fn footprint_tick(point: u32, axis: u32) -> i32 {
    let scale = f32(/*ELLIPSE_COORDINATE_SCALE*/);
    let coordinate = i32(bitcast<f32>(point) * scale);
    let lo = i32(bitcast<f32>(selection.lo[axis]) * scale);
    let hi = i32(bitcast<f32>(selection.hi[axis]) * scale);
    let distance = 2 * coordinate - lo - hi;
    return (distance * /*ELLIPSE_RADIUS*/) / (hi - lo);
}

fn ellipse_contains(point: vec3u) -> bool {
    let a = selection.hi.w & 3u;
    let b = (selection.hi.w >> 2u) & 3u;
    let u = footprint_tick(point[a], a);
    let v = footprint_tick(point[b], b);
    return /*ELLIPSE_MEMBERSHIP*/;
}

fn selected(i: u32) -> bool {
    if i >= arrayLength(&src) {
        return false;
    }
    let point = src[i];
    if point.w != 0x3f800000u || any((point.xyz & vec3u(0x7f800000u)) == vec3u(0x7f800000u)) {
        return false;
    }
    for (var axis = 0u; axis < 3u; axis++) {
        let key = comparison_key(point[axis]);
        if key < comparison_key(selection.lo[axis]) || key > comparison_key(selection.hi[axis]) {
            return false;
        }
    }
    if selection.lo.w == 1u {
        return ellipse_contains(point.xyz);
    }
    return true;
}

@compute @workgroup_size(128)
fn count_blocks(@builtin(local_invocation_index) lane: u32,
                @builtin(global_invocation_id) row: vec3u,
                @builtin(workgroup_id) block: vec3u) {
    if row.x < arrayLength(&src) && bitcast<f32>(src[row.x].w) < 0.0 {
        atomicAdd(&projection_guard, 1u);
    }
    if selected(row.x) {
        atomicAdd(&block_count, 1u);
    }
    workgroupBarrier();
    if lane == 0u {
        offsets[block.x] = atomicLoad(&block_count);
    }
}

@compute @workgroup_size(1)
fn prefix_blocks() {
    var total = 0u;
    for (var i = 0u; i < arrayLength(&offsets); i++) {
        let count = offsets[i];
        offsets[i] = total;
        total += count;
    }
    selected_count = total;
    indirect = array<u32, 3>((total + 127u) / 128u, 1u, 1u);
}

fn scatter_selected(lane: u32, row: u32, block: u32) -> u32 {
    let keep = selected(row);
    scan[lane] = select(0u, 1u, keep);
    workgroupBarrier();

    // Inclusive workgroup prefix. A barrier separates reads of each old
    // generation from writes of the next, preserving order inside a block.
    for (var stride = 1u; stride < 128u; stride *= 2u) {
        var prev = 0u;
        if lane >= stride {
            prev = scan[lane - stride];
        }
        workgroupBarrier();
        scan[lane] += prev;
        workgroupBarrier();
    }
    if keep {
        let ordinal = offsets[block] + scan[lane];
        compacted[ordinal - 1u] = src[row];
        return ordinal;
    }
    return 0u;
}

@compute @workgroup_size(128)
fn scatter_rows(@builtin(local_invocation_index) lane: u32,
                @builtin(global_invocation_id) row: vec3u,
                @builtin(workgroup_id) block: vec3u) {
    _ = scatter_selected(lane, row.x, block.x);
}

@compute @workgroup_size(128)
fn scatter_indexed(@builtin(local_invocation_index) lane: u32,
                   @builtin(global_invocation_id) row: vec3u,
                   @builtin(workgroup_id) block: vec3u) {
    let ordinal = scatter_selected(lane, row.x, block.x);
    let capacity = arrayLength(&src);
    if row.x < capacity {
        source_index[capacity + row.x] = ordinal;
    }
    if ordinal != 0u {
        source_index[ordinal - 1u] = row.x;
    }
}

@compute @workgroup_size(128)
fn reduce_bounds(@builtin(local_invocation_index) lane: u32,
                 @builtin(global_invocation_id) row: vec3u) {
    if row.x < selected_count {
        let point = compacted[row.x];
        for (var axis = 0u; axis < 3u; axis++) {
            let word = ordered(point[axis]);
            atomicMax(&local_bounds[axis], ~word);
            atomicMax(&local_bounds[axis + 3u], word);
        }
    }
    workgroupBarrier();
    if lane < 6u {
        atomicMax(&bounds[lane], atomicLoad(&local_bounds[lane]));
    }
}

@compute @workgroup_size(6)
fn decode_bounds(@builtin(local_invocation_index) lane: u32) {
    if selected_count != 0u {
        let encoded = atomicLoad(&bounds[lane]);
        let ordered_bits = select(encoded, ~encoded, lane < 3u);
        let bits = select(~ordered_bits, ordered_bits ^ 0x80000000u, (ordered_bits & 0x80000000u) != 0u);
        atomicStore(&bounds[lane], bits);
    }
}
