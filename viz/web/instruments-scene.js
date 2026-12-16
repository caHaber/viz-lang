export const flightFileLimit=1_048_576
const flightRadians=Math.PI/180
export const flightDot=(a,b)=>a[0]*b[0]+a[1]*b[1]+a[2]*b[2]
const flightCross=(a,b)=>[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]

export function flightPose({heading,pitch,bank}){
  const [h,p,r]=[heading,pitch,bank].map(n=>n*flightRadians)
  const f=[Math.sin(h)*Math.cos(p),Math.cos(h)*Math.cos(p),Math.sin(p)]
  const l=[-Math.cos(h),Math.sin(h),0]
  const u=flightCross(f,l)
  return [f,l.map((n,i)=>n*Math.cos(r)+u[i]*Math.sin(r)),
    u.map((n,i)=>n*Math.cos(r)-l[i]*Math.sin(r))]
}

export function flightCamera(yaw,pitch){
  const [ca,sa,cp,sp]=[Math.cos(yaw),Math.sin(yaw),Math.cos(pitch),Math.sin(pitch)]
  return [[ca,sa,0],[-sa*sp,ca*sp,cp],[-sa*cp,ca*cp,-sp]]
}

export function flightModelCamera(pose,camera){
  return camera.map(axis=>pose.map(basis=>flightDot(axis,basis)))
}

export function flightFaceNormal(points){
  const [a,b,c]=points
  const n=flightCross(b.map((v,i)=>v-a[i]),c.map((v,i)=>v-a[i]))
  const length=Math.hypot(...n)
  return length>1e-10?n.map(v=>v/length):[0,0,0]
}

export const publicFlightStudies=Object.freeze({
  coastal:{chart:"coastal_speed",title:"Coastal flight speeds"},
  basin:{chart:"basin_path",title:"Basin survey path"}
})
export function publicFlightScenes(){
  const [coastal,basin]=/*FLIGHT_SCENES*/[]
  return {coastal,basin}
}

// Both projections use the authored observation clock. Static annotation
// anchors would be invalidated by sorting, filtering or resampling here.
export function flightObservations(scene){
  return scene.timeline.map(({t})=>{
    const sample=scene.sample(t)
    return {t,height:sample.position[2],airspeed:sample.airspeed}
  })
}
