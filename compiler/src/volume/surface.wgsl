// Surface nets. Sites are stored in normalized texture coordinates.
struct Site { position: vec4f, normal: vec4f }
struct Arguments {
    vertices: atomic<u32>,
    instances: u32,
    first_vertex: u32,
    first_instance: u32,
}
@group(0) @binding(2) var<storage,read_write> sites:array<Site>;
@group(0) @binding(3) var<storage,read_write> emitted:array<u32>;
@group(0) @binding(4) var<storage,read_write> args:Arguments;
@group(0) @binding(5) var<storage,read> points:array<Site>;
@group(0) @binding(6) var<storage,read> edges:array<u32>;

fn crosses(a:f32,b:f32,level:f32)->bool {
    return /*CROSSING*/;
}

fn lighting(diffuse:f32, rim:f32, specular:f32)->f32 {
    return /*LIGHTING*/;
}

// Multiply by 2^32 in the exponent. Even the smallest subnormal maps
// to a normal value, while the largest accepted value stays finite.
fn scaled(sample:f32)->f32 {
    let word=bitcast<u32>(sample);
    if ((word&0x7f800000u)!=0u) { return bitcast<f32>(word+0x10000000u); }
    let magnitude=f32(word&0x7fffffu)*bitcast<f32>(0x05000000u);
    return select(magnitude,-magnitude,(word&0x80000000u)!=0u);
}

fn sample_at(cell:vec3i, limit:vec3i)->f32 {
    return scaled(textureLoad(samples, clamp(cell,vec3i(0),limit),0).r);
}

// Sum normalized crossing locations and their count. Only crossed
// edges evaluate the fraction. A flat edge on the level is excluded.
fn crossing(a:f32,b:f32,level:f32,origin:vec3f,axis:vec3f)->vec4f {
    if (!crosses(a,b,level)) { return vec4f(0); }
    return vec4f(origin+axis*clamp((level-a)/(b-a),0.0,1.0),1);
}

fn emit_edge(site:u32,axis:u32) {
    let vertex=atomicAdd(&args.vertices,6u);
    emitted[vertex/6u]=3u*site+axis;
}

@compute @workgroup_size(4,4,4)
fn extract_surface(@builtin(global_invocation_id) id:vec3u) {
    let dim=textureDimensions(samples);
    if (any(id>dim)) { return; }
    let cells=dim+vec3u(1);
    let slot=id.x+cells.x*(id.y+cells.y*id.z);
    if (slot==0u) { args.instances=1u; }

    let limit=vec3i(dim)-vec3i(1);
    let lo=vec3i(id)-vec3i(1);
    let level=scaled(v.transfer.x);
    let a=sample_at(lo,limit);
    let b=sample_at(lo+vec3i(1,0,0),limit);
    let c=sample_at(lo+vec3i(0,1,0),limit);
    let d=sample_at(lo+vec3i(1,1,0),limit);
    let e=sample_at(lo+vec3i(0,0,1),limit);
    let f=sample_at(lo+vec3i(1,0,1),limit);
    let g=sample_at(lo+vec3i(0,1,1),limit);
    let h=sample_at(lo+vec3i(1,1,1),limit);
    let bottom=vec4f(a,b,c,d);
    let top=vec4f(e,f,g,h);
    let low=min(bottom,top);
    let high=max(bottom,top);
    if (!crosses(min(min(low.x,low.y),min(low.z,low.w)),max(max(high.x,high.y),max(high.z,high.w)),level)) { return; }

    let x=vec3f(1,0,0);
    let y=vec3f(0,1,0);
    let z=vec3f(0,0,1);
    let origin=vec3f(0);
    let sum_x=crossing(a,b,level,origin,x)+crossing(c,d,level,y,x)
        +crossing(e,f,level,z,x)+crossing(g,h,level,y+z,x);
    let sum_y=crossing(a,c,level,origin,y)+crossing(b,d,level,x,y)
        +crossing(e,g,level,z,y)+crossing(f,h,level,x+z,y);
    let sum_z=crossing(a,e,level,origin,z)+crossing(b,f,level,x,z)
        +crossing(c,g,level,y,z)+crossing(d,h,level,x+y,z);
    let total=sum_x+sum_y+sum_z;
    let index=clamp(vec3f(lo)+total.xyz/total.w,origin,vec3f(limit));
    let location=(index+vec3f(0.5))/vec3f(dim);
    let gradient=vec3f(
        ((a-b)+(c-d))+((e-f)+(g-h)),
        ((a-c)+(b-d))+((e-g)+(f-h)),
        ((a-e)+(b-f))+((c-g)+(d-h)));
    let magnitude=max(max(abs(gradient.x),abs(gradient.y)),abs(gradient.z));
    var normal=vec3f(0,0,1);
    if (magnitude>0.0) {
        normal=normalize((gradient/magnitude)*vec3f(dim)/v.half_size.xyz);
    }
    sites[slot]=Site(vec4f(location,1),vec4f(normal,0));
    // One owner for each crossing. All four surrounding sites have
    // that same crossing and will have been written before rendering.
    if (all(id>vec3u(0))) {
        if (crosses(a,b,level)) { emit_edge(slot,0u); }
        if (crosses(a,c,level)) { emit_edge(slot,1u); }
        if (crosses(a,e,level)) { emit_edge(slot,2u); }
    }
}

fn backdrop(uv:vec2f)->vec3f {
    return mix(vec3f(0.027,0.055,0.102),vec3f(0.09,0.145,0.21),clamp(1-length(uv)*0.7,0,1));
}
@fragment fn surface_background(input:Varying)->@location(0) vec4f {
    return vec4f(backdrop(input.uv),1);
}

struct SurfacePoint {
    @builtin(position) position:vec4f,
    // Pack clip-space XY into the spare lanes to stay within three
    // interpolators. The fragment's reciprocal W recovers the screen UV.
    @location(0) texture_position:vec4f,
    @location(1) normal:vec4f,
    @location(2) to_eye:vec3f,
}
@vertex fn surface_vertex(@builtin(vertex_index) id:u32)->SurfacePoint {
    let edge=edges[id/6u];
    let axis=edge%3u;
    let encoded=u32(v.half_size.w);
    let nx=(encoded&255u)+1u;
    let ny=((encoded>>8u)&255u)+1u;
    let strides=vec3u(1,nx,nx*ny);
    let stride_u=strides[(axis+1u)%3u];
    let stride_v=strides[(axis+2u)%3u];
    let offset=array<u32,6>(0u,stride_u,stride_u+stride_v,0u,stride_u+stride_v,stride_v);
    let site=points[edge/3u-offset[id%6u]];
    let pos=(2.0*site.position.xyz-vec3f(1))*v.half_size.xyz;
    let yaw=v.camera.x;
    let tilt=v.camera.y;
    let forward=vec3f(cos(tilt)*sin(yaw),-cos(tilt)*cos(yaw),sin(tilt));
    let right=vec3f(cos(yaw),sin(yaw),0);
    let up=cross(forward,right);
    let eye=forward*2.5/v.camera.z;
    let to_eye=eye-pos;
    let distance_z=dot(to_eye,forward);
    let screen=vec2f(dot(pos,right)/v.camera.w,dot(pos,up))/0.58;
    return SurfacePoint(vec4f(screen,distance_z-0.1,distance_z),
        vec4f(site.position.xyz,screen.x),vec4f(site.normal.xyz,screen.y),to_eye);
}

@fragment fn surface_fragment(input:SurfacePoint)->@location(0) vec4f {
    if (v.clip.x>0.5 && input.texture_position[u32(v.clip.y)]>v.clip.z) { discard; }
    let eye=normalize(input.to_eye);
    var normal=eye;
    if (dot(input.normal.xyz,input.normal.xyz)>1e-12) { normal=normalize(input.normal.xyz); }
    if (dot(normal,eye)<0) { normal=-normal; }
    let light=normalize(vec3f(-0.51,-0.45,0.92)+0.32*eye);
    let half_vector=light+eye;
    let diffuse=clamp(dot(normal,light),0.0,1.0);
    let grazing=1.0-clamp(dot(normal,eye),0.0,1.0);
    let rim=grazing*grazing;
    var specular=0.0;
    if (dot(half_vector,half_vector)>1e-12) {
        specular=pow(clamp(dot(normal,normalize(half_vector)),0.0,1.0),36.0);
    }
    let t=volume_fraction(scaled(v.transfer.x),scaled(v.transfer.w),scaled(v.transfer.y));
    let base=pigment(t);
    let surface=base*lighting(diffuse,rim,specular)+vec3f(0.13,0.19,0.21)*rim+vec3f(0.35)*specular;
    let uv=vec2f(input.texture_position.w,input.normal.w)*input.position.w;
    return vec4f(mix(backdrop(uv),surface,v.transfer.z),1);
}
