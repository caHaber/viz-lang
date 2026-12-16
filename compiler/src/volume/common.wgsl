struct Settings {
    camera: vec4f,
    half_size: vec4f,
    transfer: vec4f,
    clip: vec4f,
}
@group(0) @binding(0) var<uniform> v:Settings;
@group(0) @binding(1) var samples:texture_3d<f32>;
struct Varying {@builtin(position) position:vec4f,@location(0) uv:vec2f}

@vertex fn volume_vertex(@builtin(vertex_index) id:u32)->Varying {
    let p=array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3))[id];
    return Varying(vec4f(p,0,1),p);
}

fn pigment(t:f32)->vec3f {
    let a=vec3f(0.1333333,0.2196078,0.5490196);
    let b=vec3f(0.1725490,0.6549020,0.6627451);
    let c=vec3f(0.9490196,0.6039216,0.3529412);
    let d=vec3f(1.0000000,0.9450980,0.6313725);
    if (t < 0.36) { return mix(a,b,t/0.36); }
    if (t < 0.72) { return mix(b,c,(t-0.36)/0.36); }
    return mix(c,d,(t-0.72)/0.28);
}

// Very small finite ranges need a scale before subtraction, particularly
// on devices that flush subnormal f32 arithmetic. Decode the significand
// and exponent and compare those values in units of the least subnormal.
fn range_value(value:f32,tiny:bool)->f32 {
    if (!tiny) { return value; }
    let bits=bitcast<u32>(value);
    let exponent=(bits>>23u)&255u;
    let mantissa=(bits&0x7fffffu)|select(0u,0x800000u,exponent!=0u);
    let magnitude=f32(mantissa)*exp2(f32(max(1u,exponent)-1u));
    return select(magnitude,-magnitude,(bits&0x80000000u)!=0u);
}

fn volume_fraction(value:f32,low:f32,high:f32)->f32 {
    if (high<=low) { return 1.0; }
    return clamp((value-low)/(high-low),0.0,1.0);
}

