// Each workgroup reduces a strided tile. A second dispatch merges the tiles
// when needed. The vertex shader reads just the first record after the
// compute passes. No bounds or positions must pass through the host.
struct Domain { low: vec4f, high: vec4f }
@group(0) @binding(0) var<storage,read> vertices: array<vec4f>;
@group(0) @binding(1) var<storage,read_write> domains: array<Domain>;
var<workgroup> work: array<Domain,64>;
fn empty_domain() -> Domain {
  // The raw projection adapter accepts the entire finite f32 range.
  let limit=bitcast<f32>(0x7f7fffffu);
  return Domain(vec4f(vec3f(limit),0), vec4f(vec3f(-limit),0));
}
fn join(a: Domain, b: Domain) -> Domain {
  return Domain(vec4f(min(a.low.xyz,b.low.xyz),a.low.w+b.low.w),
                vec4f(max(a.high.xyz,b.high.xyz),a.high.w+b.high.w));
}
fn finish(v: Domain) -> Domain {
  if(v.low.w==0.0){return v;}
  let delta=select(vec3f(0),max(vec3f(1),abs(v.low.xyz)*0.05),v.low.xyz==v.high.xyz);
  let low=v.low.xyz-delta;
  let high=v.high.xyz+delta;
  let span=high-low;
  let exponent=bitcast<vec3u>(span)&vec3u(0x7f800000u);
  // Nonempty normalized ranges must survive f32 division, including on
  // adapters that flush subnormal arithmetic. Preserve the empty sentinel.
  let invalid=any(span<=vec3f(0.0))
      || any(exponent==vec3u(0u)) || any(exponent==vec3u(0x7f800000u));
  return Domain(vec4f(low,v.low.w),vec4f(high,max(v.high.w,select(0.0,1.0,invalid))));
}
fn reduce(lane:u32, v:Domain) -> Domain {
  work[lane]=v;
  workgroupBarrier();
  for(var step=32u;step>0u;step>>=1u){
    if(lane<step){work[lane]=join(work[lane],work[lane+step]);}
    workgroupBarrier();
  }
  return work[0];
}
@compute @workgroup_size(64)
fn bounds(@builtin(local_invocation_index) lane:u32,
          @builtin(workgroup_id) group:vec3u, @builtin(num_workgroups) count:vec3u) {
  var v=empty_domain();
  for(var i=group.x*64u+lane;i<arrayLength(&vertices);i+=64u*count.x){
    let p=vertices[i];
    if(p.w==1.0){ v=join(v,Domain(vec4f(p.xyz,1),vec4f(p.xyz,0))); }
    else if(p.w<0.0){ v.high.w+=1.0; }
  }
  let tile=reduce(lane,v);
  if(lane==0u){
    if(count.x==1u){domains[0]=finish(tile);}
    else{domains[group.x]=tile;}
  }
}
@compute @workgroup_size(64)
fn merge_bounds(@builtin(local_invocation_index) lane:u32) {
  var v=empty_domain();
  for(var i=lane;i<arrayLength(&domains);i+=64u){v=join(v,domains[i]);}
  // Every lane has read its partials before lane zero writes the final record.
  storageBarrier();
  let d=reduce(lane,v);
  if(lane==0u){domains[0]=finish(d);}
}
