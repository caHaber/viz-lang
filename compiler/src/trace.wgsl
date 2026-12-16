// Procedural single-series line and scatter rendering. Point data stays in
// storage; six vertices are generated for each input point.
struct Domain { low:vec4f, high:vec4f }
struct View {
  viewport: vec4f,
  rotation: vec4f,
  palette: array<vec4f,8>,
  grid: vec4u
}
struct Vertex {
  @builtin(position) pos:vec4f,
  @location(0) local:vec2f,
  @location(1) @interpolate(flat) valid:u32
}
@group(0) @binding(0) var<storage,read> vertices:array<vec4f>;
@group(0) @binding(1) var<storage,read> domain:Domain;
@group(0) @binding(2) var<uniform> view:View;

fn read_point(i:u32)->vec4f { return vertices[i]; }

fn screen(p:vec3f)->vec2f {
  if(view.grid.z==0u){
    let unit=clamp((p.xy-domain.low.xy)/(domain.high.xy-domain.low.xy),vec2f(0),vec2f(1));
    return vec2f(72.0+unit.x*(view.viewport.x-90.0),view.viewport.y-57.0-unit.y*(view.viewport.y-91.0));
  }
  let unit=clamp((p-domain.low.xyz)/(domain.high.xyz-domain.low.xyz),vec3f(0),vec3f(1));
  let q=(unit*2.0-1.0)*vec3f(1,1,0.65);
  let r=view.rotation;
  let back=r.y*q.x+r.x*q.y;
  let flat=vec2f(r.x*q.x-r.y*q.y,r.w*back+r.z*q.z);
  let clip=flat*(2.0*view.viewport.z)/view.viewport.xy;
  return (vec2f(clip.x,-clip.y)*0.5+vec2f(0.5))*view.viewport.xy;
}
fn clip_pixel(p:vec2f)->vec2f { return vec2f(p.x*2.0/view.viewport.x-1.0,1.0-p.y*2.0/view.viewport.y); }

@vertex fn surface(@builtin(vertex_index) id:u32)->Vertex {
  let i=id/6u;
  let corner=id%6u;
  let corners=array<vec2f,6>(vec2f(-1,-1),vec2f(1,-1),vec2f(1,1),vec2f(-1,-1),vec2f(1,1),vec2f(-1,1));
  if(i>=view.grid.x || domain.high.w>0.0 || domain.low.w<1.0){return Vertex(vec4f(0,0,0,1),vec2f(0),0u);}
  let a=read_point(i);
  if(a.w<=0.0){return Vertex(vec4f(0,0,0,1),vec2f(0),0u);}
  let marker=view.grid.y==2u;
  if(marker){
    let center=screen(a.xyz);
    let px=center+corners[corner]*2.5;
    return Vertex(vec4f(clip_pixel(px),0,1),corners[corner],1u);
  }
  if(i+1u>=view.grid.x){return Vertex(vec4f(0,0,0,1),vec2f(0),0u);}
  let b=read_point(i+1u);
  if(b.w<=0.0){return Vertex(vec4f(0,0,0,1),vec2f(0),0u);}
  let pa=screen(a.xyz); let pb=screen(b.xyz);
  let d=pb-pa; let length=length(d);
  if(length<0.0001){return Vertex(vec4f(0,0,0,1),vec2f(0),0u);}
  let tangent=d/length; let normal=vec2f(-tangent.y,tangent.x)*1.25;
  let along=select(0.0,length,corners[corner].x>0.0);
  let px=pa+tangent*along+normal*corners[corner].y;
  return Vertex(vec4f(clip_pixel(px),0,1),vec2f(corners[corner].x,0),1u);
}
@fragment fn pigment(v:Vertex)->@location(0) vec4f {
  if(v.valid==0u){discard;}
  if(view.grid.y==2u && dot(v.local,v.local)>1.0){discard;}
  return view.palette[min(view.grid.w,3u)];
}
