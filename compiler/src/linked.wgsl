// Shared by native wgpu and the Wasm host. Positions, selection and bins
// stay in storage. A single small uniform update moves both brushes.
struct Domain { low:vec4f, high:vec4f }
struct Settings {
    viewport:vec4f,
    rotation:vec4f,
    palette:array<vec4f,8>,
    axes:vec4u,
    brush:vec4f,
    slice:vec4f,
    main:vec4f,
    plane:vec4f,
    bars:vec4f
}
@group(0) @binding(0) var<storage,read> positions:array<vec4f>;
@group(0) @binding(1) var<storage,read> domain:Domain;
@group(0) @binding(2) var<uniform> v:Settings;
@group(0) @binding(3) var<storage,read_write> counters:array<atomic<u32>>;
@group(0) @binding(4) var<storage,read> totals:array<u32>;
var<workgroup> partial:array<atomic<u32>,260>;

fn unit_position(i:u32)->vec3f {
    return clamp((positions[i].xyz-domain.low.xyz)/(domain.high.xyz-domain.low.xyz),vec3f(0),vec3f(1));
}
fn channels(q:vec3f)->vec3f {return vec3f(q[v.axes.x],q[v.axes.y],q[v.axes.z]);}
fn selected(c:vec3f)->bool {
    return all(c.xy>=v.brush.xy) && all(c.xy<=v.brush.zw) && c.z>=v.slice.x && c.z<=v.slice.y;
}
fn valid(i:u32)->bool {return domain.low.w>=1.0 && domain.high.w==0.0 && positions[i].w==1.0;}
@compute @workgroup_size(128)
fn histogram(@builtin(local_invocation_index) lane:u32, @builtin(global_invocation_id) id:vec3u,
             @builtin(num_workgroups) groups:vec3u){
    let n=v.axes.w;
    for(var i=id.x;i<arrayLength(&positions);i+=128u*groups.x){
        if(valid(i)){
            let c=channels(unit_position(i));
            let bin=4u+min(n-1u,u32(c.z*f32(n)));
            atomicAdd(&partial[bin],1u);
            atomicAdd(&partial[0],1u);
            if(selected(c)){
                atomicAdd(&partial[n+bin],1u);
                atomicAdd(&partial[1],1u);
            }
        }
    }
    workgroupBarrier();
    if(lane<2u){atomicAdd(&counters[lane],atomicLoad(&partial[lane]));}
    if(lane<n){
        let a=atomicLoad(&partial[4u+lane]);
        let b=atomicLoad(&partial[4u+n+lane]);
        if(a>0u){
            let old=atomicAdd(&counters[4u+lane],a);
            atomicMax(&counters[2],old+a);
        }
        if(b>0u){atomicAdd(&counters[4u+n+lane],b);}
    }
}
struct Out {
    @builtin(position) pos:vec4f,
    @location(0) color:vec4f,
    @location(1) @interpolate(flat) clip:vec4f
}
fn pixel(p:vec2f)->vec4f{return vec4f((2.0*p/v.viewport.xy-1.0)*vec2f(1,-1),0.0,1.0);}
@vertex fn particles(@builtin(vertex_index) i:u32,@builtin(instance_index) panel:u32)->Out{
    if(!valid(i)){return Out(vec4f(-4,-4,0,1),vec4f(0),vec4f(0));}
    let q=unit_position(i);
    let c=channels(q);
    let in_selection=selected(c);
    let size=clamp(105000.0/f32(arrayLength(&positions)),0.10,1.0);
    let dim=vec3f(0.022,0.046,0.086)*size*1.35;
    var color=mix(v.palette[1].rgb,v.palette[2].rgb,clamp(c.z*1.4-0.2,0.0,1.0));
    if(v.viewport.w>0.5){color=vec3f(1.0,0.49,0.18);}
    if(panel==1u){
        let p=v.plane.xy+vec2f(c.x,1.0-c.y)*v.plane.zw;
        let light=select(dim*0.25,color*size*0.27,in_selection);
        return Out(pixel(p),vec4f(light,1),v.plane);
    }
    let s=(q*2.0-1.0)*vec3f(1.0,1.0,0.61);
    let r=v.rotation;
    let back=r.y*s.x+r.x*s.y;
    let flat=vec2f(r.x*s.x-r.y*s.y,-r.w*back-r.z*s.z);
    let depth=r.z*back-r.w*s.z;
    let scale=min(v.main.z,v.main.w)*0.435*v.viewport.z;
    let center=v.main.xy+v.main.zw*0.5;
    let p=center+flat*scale/(1.0+0.125*depth);
    let light=select(dim,color*size*(0.83-depth*0.47),in_selection);
    return Out(pixel(p),vec4f(light,1),v.main);
}
@vertex fn bars(@builtin(vertex_index) id:u32,@builtin(instance_index) which:u32)->Out{
    let i=id/6u;
    let corner=array<vec2f,6>(vec2f(0,0),vec2f(1,0),vec2f(1,1),vec2f(0,0),vec2f(1,1),vec2f(0,1))[id%6u];
    let h=f32(totals[4u+which*v.axes.w+i])/max(1.0,f32(totals[2]));
    let unit=vec2f((f32(i)+corner.x*0.88)/f32(v.axes.w),1.0-h*corner.y);
    let px=v.bars.xy+unit*v.bars.zw;
    let a=select(v.palette[1].rgb,vec3f(1.0,0.55,0.24),v.viewport.w>0.5);
    let color=select(vec3f(0.19,0.28,0.45),a,which==1u);
    return Out(pixel(px),vec4f(color,1),v.bars);
}
@fragment fn pigment(o:Out)->@location(0) vec4f{
    let xy=o.pos.xy/v.slice.zw;
    if(any(xy<o.clip.xy) || any(xy>o.clip.xy+o.clip.zw)){discard;}
    return o.color;
}
