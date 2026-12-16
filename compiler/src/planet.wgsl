// Analytic projected globes and a perspective orbital camera. Equirectangular
// textures use the prime meridian at u=.5, v=0 at the north pole.
struct Camera {
    viewport:vec4f,  // CSS width, height, pixel ratio, mode (0 globe, 1 plate carrée, 2 perspective)
    right:vec4f,     // w is the Earth's prime-meridian angle
    up:vec4f,        // w is the Moon's prime-meridian angle
    back:vec4f,      // w is the camera focal length in CSS pixels
    pivot:vec4f,     // camera orbit target and viewing distance
    earth:vec4f,     // center and displayed radius
    moon:vec4f,
    map:vec4f,       // longitude, latitude in turns, globe radius or flat-map width, body
    light:vec4f,     // direction and optional graticule spacing in degrees
    style:vec4f      // source, x/y pixel density
}
@group(0) @binding(0) var<uniform> v:Camera;
@group(0) @binding(1) var projection:sampler;
@group(0) @binding(2) var blue:texture_2d<f32>;
@group(0) @binding(3) var lunar:texture_2d<f32>;
@group(0) @binding(4) var outline:texture_2d<f32>;
const PI=3.141592653589793;
const TAU=6.283185307179586;
fn world(d:vec3f)->vec3f{return d.x*v.right.xyz+d.y*v.up.xyz+d.z*v.back.xyz;}
fn globe_uv(n:vec3f,spin:f32)->vec2f{
    let lon=atan2(n.y,n.x)-spin;
    return vec2f(fract(0.5+lon/TAU),0.5-asin(clamp(n.z,-1.0,1.0))/PI);
}
fn sample_map(uv:vec2f,moon:bool,scale:f32)->vec3f{
    let pixels=max(scale,1.0);
    if(moon){return textureSampleLevel(lunar,projection,uv,max(0.0,log2(2048.0/pixels))).rgb;}
    if(v.style.x>0.5){
        let mask_level=max(0.0,log2(f32(textureDimensions(outline,0).x)/pixels));
        return textureSampleLevel(outline,projection,uv,mask_level).rgb;
    }
    return textureSampleLevel(blue,projection,uv,max(0.0,log2(5400.0/pixels))).rgb;
}
fn graticule(uv:vec2f,arc:f32)->f32{
    if(v.light.w<=0.0){return 0.0;}
    let grid=abs(fract(((uv-vec2f(0.5))*vec2f(360.,180.))/v.light.w+0.5)-0.5);
    let d=min(grid.x*max(0.08,sin(uv.y*PI)),grid.y)*v.light.w*arc/360.0;
    return (1.0-smoothstep(0.1,0.88,d))*0.40;
}
fn project_map(pixel:vec2f)->vec3f{
    let p=(pixel-v.viewport.xy*.5)*vec2f(1,-1)/v.map.z;
    let moon=v.map.w>0.5;
    let sky=vec3f(0.054,0.100,0.156);
    if(v.viewport.w<0.5){
        let r=length(p);
        if(r>1.0){return sky+vec3f(.015,.075,.11)*exp(-(r-1.0)*48.0);}
        let z=sqrt(max(0.0,1.0-r*r));
        let n=world(vec3f(p,z));
        let uv=globe_uv(n,0.0);
        let arc=TAU*v.map.z*v.viewport.z;
        let c=sample_map(uv,moon,arc);
        let brightness=select(1.,1.14,moon);
        let shade=0.72+0.30*z-0.12*(p.x-p.y);
        let color=c*brightness*shade+vec3f(0.066,0.11,0.14)*pow(1.0-z,3.0);
        return mix(color,vec3f(.9,.99,.98),graticule(uv,arc));
    }
    let uv=vec2f(fract(0.5+v.map.x+p.x),0.5-(v.map.y+p.y)*2.0);
    if(uv.y<0.0||uv.y>1.0){return sky;}
    let arc=v.map.z*v.viewport.z;
    return mix(sample_map(uv,moon,arc),vec3f(.9,.99,.98),graticule(uv,arc));
}
fn stars(d:vec3f)->vec3f{
    let p=vec3u((d+1.0)*900.);
    var h=(p.x*3266489917u) ^ (p.y*668265263u) ^ (p.z*2246822519u);
    h=(h^(h>>15u))*2246822519u;
    let star=select(0.0,0.23+f32(h&255u)/420.0,(h&65535u)<115u);
    return vec3f(.022,.047,.095)+vec3f(star);
}
fn intersect(origin:vec3f,dir:vec3f,sphere:vec4f)->vec2f{
    let offset=origin-sphere.xyz;
    let along=-dot(offset,dir);
    let closest=offset+along*dir;
    let h=sphere.w*sphere.w-dot(closest,closest);
    let entry=along-sqrt(max(0.0,h));
    return vec2f(select(1e30,entry,entry>0.0&&h>0.0),select(1e30,length(closest)/sphere.w,along>0.0));
}
fn orbit_color(pixel:vec2f)->vec3f{
    let eye=v.pivot.xyz+v.back.xyz*v.pivot.w;
    let dir=normalize(world(vec3f((pixel-v.viewport.xy*.5)*vec2f(1,-1),-v.back.w)));
    let e=intersect(eye,dir,v.earth);
    let m=intersect(eye,dir,v.moon);
    let is_moon=m.x<e.x;
    let along=min(e.x,m.x);
    if(along>=1e29){
        let haze=vec3f(.05,.20,.39)*exp(-max(0.0,e.y-1.0)*62.0);
        return stars(dir)+haze;
    }
    let sphere=select(v.earth,v.moon,is_moon);
    let n=normalize((eye-sphere.xyz)+along*dir);
    let uv=globe_uv(n,select(v.right.w,v.up.w,is_moon));
    let lit=dot(n,v.light.xyz);
    let incidence=max(0.0,-dot(n,dir));
    let scale=TAU*sphere.w*v.back.w/max(0.001,length(eye-sphere.xyz))*v.viewport.z;
    let albedo=sample_map(uv,is_moon,scale);
    let base=albedo*(0.10+1.10*pow(max(0.0,lit),0.65));
    let atmosphere=vec3f(.13,.32,.55)*pow(1.0-incidence,3.0)*smoothstep(-.4,.3,lit);
    return base+select(atmosphere,vec3f(0),is_moon);
}
@vertex fn fullscreen(@builtin(vertex_index) i:u32)->@builtin(position) vec4f{
    let p=array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
    return vec4f(p[i],0,1);
}
@fragment fn planet(@builtin(position) pos:vec4f)->@location(0) vec4f{
    let p=pos.xy/v.style.yz;
    if(v.viewport.w<1.5){return vec4f(project_map(p),1.0);}
    return vec4f(orbit_color(p),1.0);
}
