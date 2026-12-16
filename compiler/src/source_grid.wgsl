// A second consumer of a counted linked projection. Each target texel is
// one projected input ordinal. A zero inverse entry denotes an excluded
// sample. Never index the unwritten suffix of the compacted positions.
@group(0) @binding(9) var<storage,read> source_index:array<u32>;
@group(0) @binding(10) var<uniform> source_shape:vec4u;

@vertex fn grid_vertex(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
    let xy = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(xy * 2.0 - vec2f(1.0), 0.0, 1.0);
}

@fragment fn grid_color(@builtin(position) p:vec4f)->@location(0) vec4f {
    let xy = vec2u(p.xy);
    let capacity = arrayLength(&positions);
    let ordinal = xy.x + xy.y * source_shape.x;
    if any(xy >= source_shape.xy) || ordinal >= capacity || domain.high.w != 0.0 {
        return v.palette[6];
    }
    let encoded = source_index[capacity + ordinal];
    if encoded == 0u || encoded > point_count() {
        return v.palette[6];
    }
    let slot = encoded - 1u;
    if !valid(slot) { return v.palette[6]; }
    return select(v.palette[0], v.palette[3], selected(channels(unit_position(slot))));
}


// The last two settings words select an input ordinal plus one (zero to
// clear) and the sparse mark recipe. The same inverse lookup follows the
// sample through a new compaction, including same-size replacements.
@vertex fn source_focus(@builtin(vertex_index) id:u32,@builtin(instance_index) panel:u32)->SparseOut {
    let hidden = SparseOut(vec4f(-4,-4,0,1),vec4f(0),vec4f(0),vec2f(0));
    let ordinal = source_shape.z;
    let capacity = arrayLength(&positions);
    if ordinal == 0u || ordinal > capacity { return hidden; }
    let encoded = source_index[capacity + ordinal - 1u];
    if encoded == 0u || encoded > point_count() { return hidden; }
    let slot = encoded - 1u;
    if !valid(slot) { return hidden; }
    let q = unit_position(slot);
    let c = channels(q);
    let color = select(v.palette[1],v.palette[3],selected(c));
    let corners = array<vec2f,6>(vec2f(-1,-1),vec2f(1,-1),vec2f(1,1),vec2f(-1,-1),vec2f(1,1),vec2f(-1,1));
    let offset = corners[id] * 8.0;
    var clip = v.main;
    var center: vec2f;
    if panel == 0u {
        center = linked_orbit(q,select(0.435,0.245,source_shape.w != 0u)).xy;
    } else if panel == 1u {
        clip = v.plane;
        center = clip.xy + vec2f(c.x,1.0-c.y) * clip.zw;
    } else {
        clip = v.bars;
        let bin = f32(bin_index(c.z,f32(v.axes.w)));
        center = clip.xy + vec2f((bin + 0.44) * clip.z / f32(v.axes.w),clip.w - 9.0);
    }
    return SparseOut(pixel(center + offset),color,clip,offset);
}

@fragment fn focus_pigment(o:SparseOut)->@location(0) vec4f {
    let xy = o.pos.xy / v.slice.zw;
    let radius = length(o.local);
    if any(xy < o.clip.xy) || any(xy > o.clip.xy + o.clip.zw) || radius > 7.5 || (radius > 1.3 && radius < 4.0) {
        discard;
    }
    if radius < 1.3 || (radius >= 5.0 && radius < 6.5) { return vec4f(o.color.rgb,1.0); }
    if radius >= 6.5 { return vec4f(v.palette[6].rgb,1.0); }
    return vec4f(v.palette[4].rgb,1.0);
}
