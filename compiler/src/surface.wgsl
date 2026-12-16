// Indexed procedural grid. Positions never leave storage between the
// projection, domain reduction and this render pass.
struct Domain { low:vec4f, high:vec4f }
struct View {
  viewport: vec4f,
  rotation: vec4f,
  palette: array<vec4f,8>,
  grid:vec4u
}
struct Vertex {
  @builtin(position) pos:vec4f,
  @location(0) level:f32,
  @location(1) cell:vec2f,
  @location(2) @interpolate(flat) valid:u32
}
@group(0) @binding(0) var<storage,read> vertices:array<vec4f>;
@group(0) @binding(1) var<storage,read> domain:Domain;
@group(0) @binding(2) var<uniform> view:View;

fn point_index(cell:vec2u)->u32 {return cell.y*view.grid.x+cell.x;}
@vertex fn surface(@builtin(vertex_index) id:u32)->Vertex {
  let index=id/6u;
  let width=view.grid.x-1u;
  let origin=vec2u(index%width,index/width);
  let corners=array<vec2u,6>(vec2u(0,0),vec2u(1,0),vec2u(1,1),vec2u(0,0),vec2u(1,1),vec2u(0,1));
  let cell=origin+corners[id%6u];
  let enabled=vertices[point_index(origin)].w>0.0 &&
    vertices[point_index(origin+vec2u(1,0))].w>0.0 &&
    vertices[point_index(origin+vec2u(0,1))].w>0.0 &&
    vertices[point_index(origin+vec2u(1,1))].w>0.0;
  if (!enabled || domain.high.w>0.0 || domain.low.w<1.0) {
    return Vertex(vec4f(0,0,0,1),0.0,vec2f(0),0u);
  }
  let raw=vertices[point_index(cell)].xyz;
  let unit=clamp((raw-domain.low.xyz)/(domain.high.xyz-domain.low.xyz),vec3f(0),vec3f(1));
  let p=(unit*2.0-1.0)*vec3f(1,1,0.65);
  let r=view.rotation;
  let back=r.y*p.x+r.x*p.y;
  let flat=vec2f(r.x*p.x-r.y*p.y,r.w*back+r.z*p.z);
  let position=vec4f(flat*(2.0*view.viewport.z)/view.viewport.xy,
    0.5+(r.z*back-r.w*p.z)*0.25,1);
  return Vertex(position,unit.z,vec2f(cell),1u);
}
@fragment fn pigment(v:Vertex)->@location(0) vec4f {
  let step=vec2f(f32(max(view.grid.z,1u)));
  let lattice=v.cell/step;
  let distances=abs(fract(lattice+0.5)-0.5)/max(fwidth(lattice),vec2f(0.0001));
  if(v.valid==0u){discard;}
  if(min(distances.x,distances.y)<0.40){return view.palette[4];}
  return view.palette[min(u32(v.level*4.0),3u)];
}
