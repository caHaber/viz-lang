import {flowDt,flowTrailSlots} from "../web/flow-data.js"

const flowClamp=(value,low,high)=>Math.max(low,Math.min(high,value))
const flowX=[0,2],flowY=[0,1]
const clampPoint=([x,y])=>[flowClamp(x,flowX[0],flowX[1]),flowClamp(y,flowY[0],flowY[1])]

export function referenceFlowStep(velocity,point,time,dt=flowDt){
  const [u,v]=velocity(...point,time)
  const mid=clampPoint([point[0]+dt*u/2,point[1]+dt*v/2])
  const [a,b]=velocity(...mid,time+dt/2)
  if(![u,v,a,b].every(Number.isFinite))throw Error("Checked field returned a non-finite velocity.")
  return {point:clampPoint([point[0]+dt*a,point[1]+dt*b]),speed:Math.hypot(a,b)}
}

export function flowTrajectory(velocity,seed,phase,tick){
  let point=seed
  let speed=0
  const path=[]
  for(let i=0;i<tick;i++){
    if(tick-i<flowTrailSlots)path.push(point)
    ;({point,speed}=referenceFlowStep(velocity,point,phase+i*flowDt))
  }
  path.push(point)
  return {point,speed,path}
}
