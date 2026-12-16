// Explicit f32 clocks, one invocation per history lane.
struct BatchFrame {
    run:vec4u,  // particle count, slot count, previous head, steps
    view:vec4f, // CSS viewport scale and two reserved words
}
struct BatchClocks {
    pairs:array<vec4f,32>,
}
@group(0) @binding(0) var<uniform> batch:BatchFrame;
@group(0) @binding(1) var<storage,read_write> ring:array<vec4f>;
@group(0) @binding(2) var<storage,read_write> faults:atomic<u32>;
@group(0) @binding(3) var<storage,read> draw_ring:array<vec4f>;
@group(0) @binding(4) var<uniform> clock:BatchClocks;

@compute @workgroup_size(64)
fn advect_batch(@builtin(global_invocation_id) id:vec3u) {
    if(id.x>=batch.run.x){return;}
    let count=batch.run.x;
    let slots=batch.run.y;
    var head=batch.run.z;
    var point=ring[head*count+id.x];
    for(var j=0u;j<batch.run.w;j++){
        let pair=clock.pairs[j/2u];
        let sample=select(pair.xy,pair.zw,(j&1u)==1u);
        if(point.w==1.0){
            point=flow_step(point.xy,sample.x,sample.y);
            if(point.w!=1.0){atomicAdd(&faults,1u);}
        }
        head=select(head+1u,0u,head+1u==slots);
        ring[head*count+id.x]=point;
    }
}

fn flow_display_head()->u32{return (batch.run.z+batch.run.w)%batch.run.y;}
fn flow_display_point(index:u32,age:u32)->vec4f{
    let slot=(flow_display_head()+batch.run.y-age)%batch.run.y;
    return draw_ring[slot*batch.run.x+index];
}
// These presentation entries preserve the current hosts' appearance and
// command shape. Both read positions from the same portable ring.
struct FlowOutput {
    @builtin(position) position:vec4f,
    @location(0) color:vec4f,
}

@vertex fn native_trail(@builtin(vertex_index) vertex:u32,@builtin(instance_index) age:u32)->FlowOutput {
    let current=flow_display_point(vertex/2u,age);
    let earlier=flow_display_point(vertex/2u,age+1u);
    let point=select(current.xy,earlier.xy,(vertex&1u)==1u);
    let mix_factor=clamp(current.z*3.5,0.0,1.0);
    let cold=mix(vec3f(0.165,0.431,0.856),vec3f(0.416,0.964,0.871),min(1.0,mix_factor*1.6));
    let color=mix(cold,vec3f(1.0,0.635,0.338),max(0.0,mix_factor*2.5-1.5));
    let opacity=1.0-f32(age)/f32(batch.run.y-1u);
    let clip=point*vec2f(1,2)-vec2f(1);
    let valid=current.w==1.0&&earlier.w==1.0;
    return FlowOutput(vec4f(clip,0,1),vec4f(color,select(0.0,opacity*opacity,valid)));
}

fn browser_vertex(point:vec4f,alpha:f32,visible:bool)->FlowOutput {
    if(!visible||point.w!=1.0){return FlowOutput(vec4f(-4,-4,0,1),vec4f(0));}
    let clip=(point.xy*vec2f(1,2)-vec2f(1))*batch.view.xy;
    let speed=clamp(point.z/0.44,0,1);
    let slow=vec3f(0.16,0.81,0.75);
    let fast=vec3f(1.0,0.59,0.29);
    return FlowOutput(vec4f(clip,0,1),vec4f(mix(slow,fast,speed),alpha));
}
@vertex fn browser_trail(@builtin(vertex_index) vertex:u32,@builtin(instance_index) index:u32)->FlowOutput{
    let segments=u32(batch.view.z);
    let offset=vertex/2u;
    let a=flow_display_point(index,segments-offset);
    let b=flow_display_point(index,segments-offset-1u);
    let point=select(a,b,vertex%2u==1u);
    let age=f32(offset+1u)/f32(max(1u,segments));
    return browser_vertex(point,0.075+0.53*age*age,a.w==1.0&&b.w==1.0);
}
@vertex fn browser_head(@builtin(instance_index) index:u32)->FlowOutput{
    return browser_vertex(flow_display_point(index,0u),0.82,true);
}
@fragment fn flow_pigment_portable(input:FlowOutput)->@location(0) vec4f{return input.color;}
