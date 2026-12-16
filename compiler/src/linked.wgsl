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
/*COUNT_BINDING*/
@group(0) @binding(6) var<storage,read_write> cumulative_totals:array<u32>;
@group(0) @binding(7) var<storage,read_write> equal_tail_result:array<vec4u,2>;
@group(0) @binding(8) var<storage,read> equal_tail_draw:array<vec4u,2>;
var<workgroup> partial:array<atomic<u32>,260>;

fn point_count()->u32 {return /*POINT_COUNT*/;}

fn unit_quotient(offset:vec3f,span:vec3f)->vec3f { return /*NORMALIZATION*/; }

fn unit_position(i:u32)->vec3f {
    let span = domain.high.xyz - domain.low.xyz;
    // The producer admits only finite positive spans for nonempty domains;
    // saturating first makes the quotient's declared offset contract explicit.
    let offset = clamp(positions[i].xyz - domain.low.xyz,vec3f(0.0),span);
    let unit = unit_quotient(offset,span);
    return select(unit,vec3f(0.0),unit==vec3f(0.0));
}
fn channels(q:vec3f)->vec3f {return vec3f(q[v.axes.x],q[v.axes.y],q[v.axes.z]);}
fn bin_index(value:f32,bins:f32)->u32 {
    // Saturate even custom results before indexing workgroup memory.
    return u32(clamp(/*BIN*/,0.0,bins-1.0));
}
fn selected(c:vec3f)->bool {
    return /*SELECTION*/;
}
fn valid(i:u32)->bool {return domain.low.w>=1.0 && domain.high.w==0.0 && positions[i].w==1.0;}
@compute @workgroup_size(128)
fn histogram(@builtin(local_invocation_index) lane:u32, @builtin(global_invocation_id) id:vec3u,
             @builtin(num_workgroups) groups:vec3u){
    let n=v.axes.w;
    for(var i=id.x;i<point_count();i+=128u*groups.x){
        if(valid(i)){
            let c=channels(unit_position(i));
            let bin=4u+bin_index(c.z,f32(n));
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
// The host preserves the full-population totals and their peak. This
// dispatch observes the same retained projection and changes only the
// selected count and the selected bins.
@compute @workgroup_size(128)
fn histogram_selected(@builtin(local_invocation_index) lane:u32, @builtin(global_invocation_id) id:vec3u,
                      @builtin(num_workgroups) groups:vec3u){
    let n=v.axes.w;
    for(var i=id.x;i<point_count();i+=128u*groups.x){
        if(valid(i)){
            let c=channels(unit_position(i));
            if(selected(c)){
                let bin=4u+bin_index(c.z,f32(n));
                atomicAdd(&partial[bin],1u);
                atomicAdd(&partial[1],1u);
            }
        }
    }
    workgroupBarrier();
    if(lane==0u){
        let count=atomicLoad(&partial[1]);
        if(count>0u){atomicAdd(&counters[1],count);}
    }
    if(lane<n){
        let count=atomicLoad(&partial[4u+lane]);
        if(count>0u){atomicAdd(&counters[4u+n+lane],count);}
    }
}
// The host binds exact, equal-length buffers for 4 through 128 bins. The
// checked row cap (2^20) bounds every prefix and makes u32 additions exact.
@compute @workgroup_size(1)
fn cumulative(){
    let n=(arrayLength(&totals)-4u)/2u;
    var all=0u;
    var selected_count=0u;
    for(var i=0u;i<n;i++){
        all+=totals[4u+i];
        selected_count+=totals[4u+n+i];
        cumulative_totals[4u+i]=all;
        cumulative_totals[4u+n+i]=selected_count;
    }
    cumulative_totals[0]=all;
    cumulative_totals[1]=selected_count;
    // Normalize both bar series by the full population.
    cumulative_totals[2]=all;
    cumulative_totals[3]=0u;
}
const EMPTY_RANK_BIN:u32=0xffffffffu;
// Called only for 1..2^20 valid rows, with numerators 1, 5 and 9.
fn decile_rank(count:i32,numerator:i32)->u32 {
    return u32(/*DECILE_RANK*/);
}
fn population_bins(base:u32,n:u32,count:u32)->vec4u {
    var found=vec3u(EMPTY_RANK_BIN);
    if(count==0u){return vec4u(count,found);}
    let rank=vec3u(decile_rank(i32(count),1),decile_rank(i32(count),5),decile_rank(i32(count),9));
    var prefix=0u;
    for(var i=0u;i<n;i++){
        prefix+=totals[base+i];
        if(found.x==EMPTY_RANK_BIN&&prefix>=rank.x){found.x=i;}
        if(found.y==EMPTY_RANK_BIN&&prefix>=rank.y){found.y=i;}
        if(prefix>=rank.z){
            found.z=i;
            break;
        }
    }
    return vec4u(count,found);
}
@compute @workgroup_size(1)
fn equal_tail_bins(){
    let n=(arrayLength(&totals)-4u)/2u;
    equal_tail_result[0]=population_bins(4u,n,totals[0]);
    equal_tail_result[1]=population_bins(4u+n,n,totals[1]);
}
struct Out {
    @builtin(position) pos:vec4f,
    @location(0) color:vec4f,
    @location(1) @interpolate(flat) clip:vec4f
}
fn pixel(p:vec2f)->vec4f{return vec4f((2.0*p/v.viewport.xy-1.0)*vec2f(1,-1),0.0,1.0);}
fn linked_orbit(q:vec3f,factor:f32)->vec3f{
    let s=(q*2.0-1.0)*vec3f(1.0,1.0,0.61);
    let r=v.rotation;
    let back=r.y*s.x+r.x*s.y;
    let flat=vec2f(r.x*s.x-r.y*s.y,-r.w*back-r.z*s.z);
    let depth=r.z*back-r.w*s.z;
    let scale=min(v.main.z,v.main.w)*factor*v.viewport.z;
    let center=v.main.xy+v.main.zw*0.5;
    let p=center+flat*scale/(1.0+0.125*depth);
    return vec3f(p,depth);
}
@vertex fn particles(@builtin(vertex_index) i:u32,@builtin(instance_index) panel:u32)->Out{
    if(!valid(i)){return Out(vec4f(-4,-4,0,1),vec4f(0),vec4f(0));}
    let q=unit_position(i);
    let c=channels(q);
    let in_selection=selected(c);
    let size=clamp(105000.0/f32(point_count()),0.10,1.0);
    let dim=vec3f(0.022,0.046,0.086)*size*1.35;
    var color=mix(v.palette[1].rgb,v.palette[2].rgb,clamp(c.z*1.4-0.2,0.0,1.0));
    if(v.viewport.w>0.5){color=vec3f(1.0,0.49,0.18);}
    if(panel==1u){
        let p=v.plane.xy+vec2f(c.x,1.0-c.y)*v.plane.zw;
        let light=select(dim*0.25,color*size*0.27,in_selection);
        return Out(pixel(p),vec4f(light,1),v.plane);
    }
    let loc=linked_orbit(q,0.435);
    let p=loc.xy;
    let depth=loc.z;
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
@vertex fn equal_tail_markers(@builtin(vertex_index) id:u32,@builtin(instance_index) which:u32)->Out{
    let bins=equal_tail_draw[which];
    if(bins.x==0u||bins.w==EMPTY_RANK_BIN){
        return Out(vec4f(-4,-4,0,1),vec4f(0),vec4f(0));
    }
    let corner=array<vec2f,6>(vec2f(0,0),vec2f(1,0),vec2f(1,1),vec2f(0,0),vec2f(1,1),vec2f(0,1))[id%6u];
    let bin_width=v.bars.z/f32(v.axes.w);
    let at=(vec3f(bins.yzw)+0.5)*bin_width;
    let shape=id/6u;
    let y=4.0+8.0*f32(which);
    var x=mix(at.x,at.z,corner.x);
    var dy=y+2.0+2.0*corner.y;
    if(shape!=0u){
        x=at[shape-1u]+(corner.x-0.5)*1.5;
        dy=y+6.0*corner.y;
    }
    let background=vec3f(0.05,0.09,0.15);
    let all_color=vec3f(0.81,0.87,1.0);
    let selected_color=vec3f(1.0,0.73,0.30);
    let color=select(all_color,selected_color,which==1u);
    let light=select(mix(color,background,0.23),color,shape==2u);
    return Out(pixel(v.bars.xy+vec2f(x,dy)),vec4f(light,1),v.bars);
}
@fragment fn pigment(o:Out)->@location(0) vec4f{
    let xy=o.pos.xy/v.slice.zw;
    if(any(xy<o.clip.xy) || any(xy>o.clip.xy+o.clip.zw)){discard;}
    return o.color;
}

// Sparse points use an instanced quad. The fragment shader fits a soft cross
// into that quad in CSS pixels while the ordinary point-list stays unchanged.
struct SparseOut {
    @builtin(position) pos:vec4f,
    @location(0) color:vec4f,
    @location(1) @interpolate(flat) clip:vec4f,
    @location(2) local:vec2f,
}
@vertex fn sparse_particles(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->SparseOut{
    let n=point_count();
    if(n==0u){return SparseOut(vec4f(-4,-4,0,1),vec4f(0),vec4f(0),vec2f(0));}
    let i=instance%n;
    if(!valid(i)){return SparseOut(vec4f(-4,-4,0,1),vec4f(0),vec4f(0),vec2f(0));}
    let panel=instance/n;
    let q=unit_position(i);
    let c=channels(q);
    let in_selection=selected(c);
    let corners=array<vec2f,6>(vec2f(-1,-1),vec2f(1,-1),vec2f(1,1),vec2f(-1,-1),vec2f(1,1),vec2f(-1,1));
    let offset=corners[vertex]*2.5;
    var color=mix(v.palette[1].rgb,v.palette[2].rgb,clamp(c.z*1.4-0.2,0.0,1.0));
    if(v.viewport.w>0.5){color=vec3f(1.0,0.49,0.18);}
    let dim=vec3f(0.075,0.113,0.18);
    if(panel==1u){
        let p=v.plane.xy+vec2f(c.x,1.0-c.y)*v.plane.zw;
        let light=select(dim,color*0.64,in_selection);
        return SparseOut(pixel(p+offset),vec4f(light,1),v.plane,offset);
    }
    // At the default zoom, the extrema of the full normalized cube stay
    // inside the smaller panel dimension for every rotation.
    let loc=linked_orbit(q,0.245);
    let p=loc.xy;
    let depth=loc.z;
    let light=select(dim,color*clamp(0.92-depth*0.27,0.50,1.0),in_selection);
    return SparseOut(pixel(p+offset),vec4f(light,1),v.main,offset);
}
@fragment fn sparse_pigment(o:SparseOut)->@location(0) vec4f{
    let local=abs(o.local);
    let cross_distance=max(min(local.x,local.y)-0.47,max(local.x,local.y)-1.72);
    let aa=0.5/min(v.slice.z,v.slice.w);
    let coverage=1.0-smoothstep(-aa,aa,cross_distance);
    let weight=mix(0.50,1.0,1.0-smoothstep(0.3,1.2,length(local)));
    let xy=o.pos.xy/v.slice.zw;
    if(any(xy<o.clip.xy) || any(xy>o.clip.xy+o.clip.zw) || coverage<=0.0){discard;}
    return vec4f(o.color.rgb*coverage*weight,1.0);
}
