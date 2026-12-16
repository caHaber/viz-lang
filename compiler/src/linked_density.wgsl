
// Optional second reduction over retained positions. Both the draw arguments
// and the row-major cell planes stay on the device. Columns increase to the
// right, rows increase UP. The final row and column include the value 1.
@group(0) @binding(11) var<storage,read_write> field_cells:array<atomic<u32>>;
@group(0) @binding(12) var<storage,read> cell_counts:array<u32>;

fn density_gain(frequency:f32,selected_share:f32)->f32 {
    return /*GAIN*/;
}

fn density_status()->u32 {
    // The producer folds unusable normalization spans into its general
    // failure flag. Keep the more specific inspection reason when possible.
    let projection=select(0u,1u,domain.high.w!=0.0);
    if (domain.low.w==0.0) { return projection; }
    let span=domain.high.xyz-domain.low.xyz;
    let exponent=bitcast<vec3u>(span)&vec3u(0x7f800000u);
    if (any(span<=vec3f(0)) || any(exponent==vec3u(0u)) || any(exponent==vec3u(0x7f800000u))) {
        return 2u;
    }
    return projection;
}

fn accumulate_density(start:u32,stride:u32,full:bool) {
    let status=density_status();
    let count=point_count();
    if (full && start==0u) {
        atomicStore(&field_cells[4],status);
        if (status==0u && domain.low.w>=1.0) {
            let sparse=arrayLength(&positions)<=/*MAX_SPARSE*/u;
            // One instance for point lists, one per row for billboard quads.
            atomicStore(&field_cells[0],select(count,6u,sparse));
            atomicStore(&field_cells[1],select(1u,count,sparse));
        }
    }
    if (status!=0u || domain.low.w<1.0) { return; }
    var peak=0u;
    for (var i=start;i<count;i+=stride) {
        if (!valid(i)) { continue; }
        let c=channels(unit_position(i));
        let hit=selected(c);
        if (full || hit) {
            let cell=bin_index(c.x,32.0)+32u*bin_index(c.y,32.0);
            if (full) {
                let previous=atomicAdd(&field_cells[6u+cell],1u);
                peak=max(peak,previous+1u);
            }
            if (hit) { atomicAdd(&field_cells[1030u+cell],1u); }
        }
    }
    if (peak!=0u) { atomicMax(&field_cells[5],peak); }
}

@compute @workgroup_size(128)
fn density_full(@builtin(global_invocation_id) id:vec3u,@builtin(num_workgroups) groups:vec3u) {
    accumulate_density(id.x,128u*groups.x,true);
}

@compute @workgroup_size(128)
fn density_brush(@builtin(global_invocation_id) id:vec3u,@builtin(num_workgroups) groups:vec3u) {
    accumulate_density(id.x,128u*groups.x,false);
}

@vertex fn density_cells(@builtin(vertex_index) vertex:u32)->Out {
    let cell=vertex/6u;
    let n=cell_counts[6u+cell];
    if (n==0u || cell_counts[4]!=0u) {
        return Out(vec4f(-4,-4,0,1),vec4f(0),vec4f(0));
    }
    let peak=max(n,cell_counts[5]);
    let share=f32(cell_counts[1030u+cell])/f32(n);
    let frequency=clamp(log2(f32(n)+1.0)/log2(f32(peak)+1.0),0.0,1.0);
    let gain=density_gain(frequency,clamp(share,0.0,1.0));
    let cold=mix(vec3f(0.18,0.32,0.66),vec3f(0.30,0.95,0.89),gain);
    let warm=mix(vec3f(0.94,0.36,0.07),vec3f(1,0.85,0.39),frequency);
    // Both hosts send these six brush components, including the 24-byte
    // native update that leaves the viewport words unchanged.
    let filtered=any(v.brush!=vec4f(0,0,1,1)) || any(v.slice.xy!=vec2f(0,1));
    let color=mix(cold,warm,select(0.0,share,filtered))*(0.36+0.64*gain);
    let corner=array<vec2f,6>(vec2f(0,0),vec2f(1,0),vec2f(1,1),vec2f(0,0),vec2f(1,1),vec2f(0,1))[vertex%6u];
    let size=v.plane.zw/32.0;
    let inset=min(vec2f(0.38),size*0.06);
    let p=v.plane.xy+vec2f(f32(cell%32u),31.0-f32(cell/32u))*size+inset+corner*(size-2.0*inset);
    return Out(pixel(p),vec4f(color,1),v.plane);
}
