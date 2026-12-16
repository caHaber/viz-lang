// Original JavaScript telemetry implementation for independent cross-checks.
const flightFormat="viz-flight-scene@1"
export const flightFileLimit=1_048_576
const flightMaxRows=4096
const flightUnits={position:"m",time:"s",attitude:"deg",airspeed:"m/s",wind:"m/s"}
const flightAngles={heading:"clockwise_grid_north",pitch:"positive_nose_up",bank:"positive_right_wing_down",wind:"from_clockwise_grid_north"}
const flightGeometry={asset:"research_aircraft.glb",forward:"+X",up:"+Z"}
const flightBound=(n,low,high)=>Number.isFinite(n)&&n>=low&&n<=high
const flightMix=(a,b,w)=>a+(b-a)*w
const flightWrap=value=>((value%360)+360)%360
const flightAngle=(a,b,w)=>flightWrap(a+(flightWrap(b-a+180)-180)*w)
const flightVec=(a,lo,hi)=>Array.isArray(a)&&a.length===3&&a.every(n=>flightBound(n,lo,hi))
const flightEnu=(p,frame)=>frame==="local_ned"?[p[1],p[0],-p[2]]:[...p]

export function checkFlightScene(raw){
  if(raw?.format!==flightFormat)throw Error("Expected a viz-flight-scene@1 JSON document.")
  const string=value=>typeof value==="string"&&value.trim()&&value.length<=220
  if(!string(raw.title)||!string(raw.provenance?.source)||!string(raw.provenance?.license)||
    !["synthetic","observed"].includes(raw.provenance?.kind))throw Error("Declare a title, source, licence and synthetic or observed provenance.")
  if(!["local_enu","local_ned"].includes(raw.frame?.id)||!string(raw.frame?.origin)||
    raw.frame?.vertical_reference!=="height_above_local_origin")throw Error("Declare a local ENU or NED origin and height above that origin.")
  if(Object.entries(flightUnits).some(([key,value])=>raw.units?.[key]!==value))
    throw Error("Supported units are metres, seconds, degrees and metres per second for speed.")
  if(Object.entries(flightAngles).some(([key,value])=>raw.angles?.[key]!==value))
    throw Error("Declare grid-north heading and wind-from angles, pitch up and right-wing-down bank.")
  if(Object.entries(flightGeometry).some(([key,value])=>raw.geometry?.[key]!==value))
    throw Error("Select the bundled research aircraft with its +X forward and +Z up axes.")
  if(raw.interpolation!=="linear_short_arc")throw Error("Declare linear interpolation with short-arc bearings.")
  const {camera,lighting,rows}=raw
  if(camera?.projection!=="orthographic"||!flightBound(camera.azimuth_deg,-180,180)||
    !flightBound(camera.elevation_deg,-70,70)||!flightBound(camera.zoom,.6,2.2))
    throw Error("Declare an orthographic camera with bounded azimuth, elevation and zoom.")
  if(!flightVec(lighting?.key_enu,-1,1)||Math.hypot(...lighting.key_enu)<.1||
    !flightBound(lighting.ambient,.2,1)||!flightBound(lighting.diffuse,0,1)||
    lighting.ambient+lighting.diffuse>1.5)throw Error("Declare a finite world-space light direction, ambient and diffuse strength.")
  if(!Array.isArray(rows)||rows.length<2||rows.length>flightMaxRows)
    throw Error("Supply between 2 and 4,096 trajectory rows.")
  let previous=-Infinity
  const timeline=rows.map((row,i)=>{
    if(!flightBound(row?.t,0,86_400)||(i===0&&row.t!==0)||row.t-previous<.1-1e-9)
      throw Error("Time must start at zero and increase by at least 0.1 s per row.")
    previous=row.t
    if(!flightVec(row.position,-100_000,100_000))
      throw Error("Each row needs three finite positions within 100 km of the local origin.")
    if(!flightBound(row.heading,0,360)||row.heading===360||!flightBound(row.pitch,-80,80)||!flightBound(row.bank,-80,80)||
      !flightBound(row.airspeed,0,250)||!flightBound(row.wind_from,0,360)||row.wind_from===360||!flightBound(row.wind_speed,0,100))
      throw Error("Check each row’s attitude, wind and airspeed ranges.")
    return {...row,position:flightEnu(row.position,raw.frame.id)}
  })
  const length=Math.hypot(...lighting.key_enu)
  return {...raw,timeline,duration:previous,lighting:{...lighting,key_enu:lighting.key_enu.map(n=>n/length)}}
}

export function sampleFlight(scene,time){
  const t=flightBound(time,0,scene.duration)?time:Math.max(0,Math.min(scene.duration,Number(time)||0))
  const rows=scene.timeline
  let low=0,high=rows.length-1
  while(high-low>1){
    const mid=(low+high)>>1
    if(rows[mid].t<=t)low=mid;else high=mid
  }
  const a=rows[low],b=rows[high]
  const w=(t-a.t)/(b.t-a.t)
  return {t,position:a.position.map((n,i)=>flightMix(n,b.position[i],w)),
    heading:flightAngle(a.heading,b.heading,w),pitch:flightMix(a.pitch,b.pitch,w),bank:flightMix(a.bank,b.bank,w),
    airspeed:flightMix(a.airspeed,b.airspeed,w),wind_from:flightAngle(a.wind_from,b.wind_from,w),
    wind_speed:flightMix(a.wind_speed,b.wind_speed,w),vertical:(b.position[2]-a.position[2])/(b.t-a.t)}
}
