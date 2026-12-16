import {flightClock} from "./timeline.js"
import {orbitMath} from "./navigation.js"

// Link time to the same checked definition used by the profile and the model.
// Orbit samples are elapsed days, not predictions for a calendar date.
export async function orbitalSeries(runtime,source) {
  const {mul,unit,cross,lonlat}=orbitMath
  const {invoke:height}=await runtime.std.wasm.compile(source,"ascent_height")
  const earth=6371,moon=1737.4,lunar=runtime.orbit(0,{path:513})
  const {ascent,period,end}=flightClock
  const elements={semi_major_axis_km:earth+height(1),eccentricity:0,inclination_deg:32,
    ascending_node_deg:-25,argument_of_periapsis_deg:0,mean_anomaly_at_epoch_deg:0,
    period_days:period/1440,epoch_day:0}
  const ratio=t=>t*end/ascent
  function flight(t) {
    const minute=t*end,p=ratio(t)
    const day=(minute-ascent)/1440
    const orbit=runtime.orbit(day,{elements})
    const altitude=height(p)
    const pos=mul(unit(orbit.position_km),earth+altitude)
    return {minute,altitude,position:pos,velocity:orbit.velocity_km_per_day,
      stage:p<1?"Illustrated ascent":"Circular orbit",day}
  }
  const track=points=>runtime.bind(source,"orbit_path",points.map(([x,y,z])=>({x,y,z}))).series[0].points
  const arc=Array.from({length:513},(_,i)=>flight(i/512))
  const earthTrack=track(arc.map(f=>f.position))
  const moonTrack=track(lunar.path)
  const range=runtime.bind(source,"lunar_range",lunar.path.map((p,i)=>({
    day:i/512*lunar.period_days,km:Math.hypot(...p)
  }))).series[0].points
  const altitude=runtime.bind(source,"altitude",arc.map(({minute},i)=>({
    minute,progress:ratio(i/512)
  }))).series[0].points
  const normal=unit(cross(arc.at(-1).position,arc.at(-1).velocity))
  return {range,altitude,earthTrack,moonTrack,flight,normal,ascent,end,earth,moon,
    period:lunar.period_days,flightPeriod:period,craftView:lonlat(normal),
    state(launch,t,trueSize){
      const craft=launch?flight(t):null
      const day=craft?craft.minute/1440:t*lunar.period_days
      const moonState=runtime.orbit(day)
      const p=moonState.position_km
      const factor=launch||trueSize?1:12
      return {moonState,craft,day,factor,track:launch?earthTrack:moonTrack,
        earth:[0,0,0,earth*factor],moon:[...p,moon*factor],
        spin:[2*Math.PI*(day%1),Math.atan2(-p[1],-p[0])]}
    }}
}

// The overlay uses the same eye position and projection as planet.wgsl.
// Clip trails and spacecraft that fall behind the limb of either sphere.
export function inShadowOfBody(eye,p,spheres) {
  const {sub,dot,mul}=orbitMath
  const v=sub(p,eye),d=dot(v,v)
  if(d<1e-12)return false
  for(const sphere of spheres){
    const a=sub(sphere,eye),t=dot(a,v)/d
    if(t<=0||t>=1)continue
    const delta=sub(a,mul(v,t))
    if(dot(delta,delta)<sphere[3]**2)return true
  }
  return false
}

export function paintPath(ctx,camera,sample,t) {
  const {track,earth,moon,craft}=sample
  const eye=camera.eye,spheres=[earth,moon]
  const path=new Path2D(),past=new Path2D()
  let continuation=false,old=null
  const current=t*(track.length-1)
  for(let i=0;i<track.length;i++){
    const v=track[i],p=camera.project(v)
    if(p.depth<=0||(!craft&&Math.hypot(...orbitMath.sub(moon,v))<moon[3])||inShadowOfBody(eye,v,spheres)){
      continuation=false
      continue
    }
    if(continuation){
      path.lineTo(p.x,p.y)
      if(i<=current){past.moveTo(old.x,old.y);past.lineTo(p.x,p.y)}
    }else path.moveTo(p.x,p.y)
    continuation=true;old=p
  }
  ctx.save()
  ctx.lineWidth=1.3;ctx.setLineDash([4,5]);ctx.strokeStyle="#c5e7ebbc";ctx.stroke(path)
  ctx.setLineDash([]);ctx.lineWidth=2;ctx.strokeStyle=craft?"#f6a660":"#a6e6db";ctx.stroke(past)
  ctx.restore()
}

export function paintVehicle(ctx,x,y,dx,dy,ascent) {
  ctx.save();ctx.translate(x,y);ctx.rotate(Math.atan2(dy,dx)+Math.PI*.5)
  ctx.shadowColor="#101c2d";ctx.shadowBlur=5
  if(ascent){
    ctx.fillStyle="#ef8654";ctx.beginPath();ctx.moveTo(-3,9);ctx.lineTo(0,22);ctx.lineTo(3,9);ctx.fill()
  }
  ctx.beginPath()
  ctx.moveTo(-4,10);ctx.bezierCurveTo(-7,-4,-3,-12,0,-15);ctx.bezierCurveTo(3,-12,7,-4,4,10)
  ctx.closePath();ctx.fillStyle="#faf5ec";ctx.fill()
  ctx.shadowBlur=0;ctx.lineWidth=1.3;ctx.strokeStyle="#142448";ctx.stroke()
  ctx.fillStyle="#297387";ctx.beginPath();ctx.arc(0,-4,2.5,0,Math.PI*2);ctx.fill()
  ctx.fillStyle="#e96e3d";ctx.fillRect(-4,4,8,3)
  ctx.restore()
}
