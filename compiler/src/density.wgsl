// Large planar scatter. A pixel accumulates the contribution of every sample.
// Center and zoom are normalized in chart space, independent of pixel ratio.
struct Domain { low:vec4f, high:vec4f }
struct View {
  viewport:vec4f,
  center:vec4f,
  palette:array<vec4f,8>,
  grid:vec4u
}
@group(0) @binding(0) var<storage,read> samples:array<vec4f>;
@group(0) @binding(1) var<storage,read> domain:Domain;
@group(0) @binding(2) var<uniform> v:View;
struct Dot {
  @builtin(position) position:vec4f,
  @location(0) pigment:vec3f
}
fn normalized(p:vec2f)->vec2f {
  return clamp((p-domain.low.xy)/(domain.high.xy-domain.low.xy),vec2f(0),vec2f(1));
}
fn scale()->f32{return min(v.viewport.x,v.viewport.y)*0.93*v.viewport.z;}
@vertex fn density(@builtin(vertex_index) i:u32)->Dot{
  let p=samples[i];
  if(p.w!=1.0 || domain.low.w<1.0 || domain.high.w>0.0){
    return Dot(vec4f(4,4,0,1),vec3f(0));
  }
  let u=normalized(p.xy);
  let clip=(u-v.center.xy)*2.0*scale()/v.viewport.xy;
  let strength=clamp(0.026*pow(v.viewport.z,1.3)*sqrt(1048576.0/f32(v.grid.x)),0.018,0.74);
  let color=mix(v.palette[1].rgb,v.palette[2].rgb,smoothstep(0.18,0.86,u.x*0.72+u.y*0.28));
  return Dot(vec4f(clip,0,1),color*strength);
}
@fragment fn density_color(dot:Dot)->@location(0) vec4f{return vec4f(dot.pigment,1.0);}

// Optional explicit inspection. The two reductions return exactly one hit,
// encoded as x, y, row id, squared distance and normalized position.
struct Hit { value:vec4f, unit:vec4f }
@group(0) @binding(3) var<storage,read_write> hits:array<Hit>;
var<workgroup> part:array<Hit,64>;
fn empty()->Hit{return Hit(vec4f(0,0,-1,1e30),vec4f(0));}
fn nearer(a:Hit,b:Hit)->Hit{
  if(a.value.w<b.value.w || (a.value.w==b.value.w && a.value.z<b.value.z)){return a;}
  return b;
}
fn best(lane:u32,h:Hit)->Hit{
  part[lane]=h;
  workgroupBarrier();
  for(var n=32u;n>0u;n>>=1u){
    if(lane<n){part[lane]=nearer(part[lane],part[lane+n]);}
    workgroupBarrier();
  }
  return part[0];
}
@compute @workgroup_size(64)
fn nearest(@builtin(local_invocation_index) lane:u32,@builtin(global_invocation_id) id:vec3u,
           @builtin(workgroup_id) group:vec3u,@builtin(num_workgroups) count:vec3u){
  var h=empty();
  for(var i=id.x;i<arrayLength(&samples);i+=64u*count.x){
    if(samples[i].w==1.0 && domain.low.w>=1.0 && domain.high.w==0.0){
      let q=normalized(samples[i].xy);
      let d=(q-v.center.zw)*scale();
      h=nearer(h,Hit(vec4f(samples[i].xy,f32(i),dot(d,d)),vec4f(q,0,1)));
    }
  }
  let r=best(lane,h);
  if(lane==0u){hits[group.x]=r;}
}
@compute @workgroup_size(64)
fn nearest_final(@builtin(local_invocation_index) lane:u32){
  var h=empty();
  for(var i=lane;i<arrayLength(&hits);i+=64u){h=nearer(h,hits[i]);}
  storageBarrier();
  let r=best(lane,h);
  if(lane==0u){hits[0]=r;}
}
