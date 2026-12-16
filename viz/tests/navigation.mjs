import assert from "node:assert/strict"
import {surfaceCamera,orbitMath as m} from "../web/navigation.js"
const near=(a,b,eps=1e-8)=>assert.ok(Math.abs(a-b)<eps,`${a} != ${b}`)
for(const flat of [false,true]){
  const cam=surfaceCamera(177,flat?0:66);cam.resize(920,580);cam.setFlat(flat)
  const p=[598,225],q=[471,304]
  const ll=cam.unproject(p)
  cam.zoomBy(3.4,p)
  const a=cam.project(...ll);near(a.x,p[0]);near(a.y,p[1])
  cam.gesture(p,q,1.7)
  const b=cam.project(...ll);near(b.x,q[0]);near(b.y,q[1])
  cam.center(179,0,5);cam.pan(-100,0)
  assert.ok(cam.position()[0]<0)
  assert.ok(cam.unproject([460,290]).every(Number.isFinite))
}
const cam=surfaceCamera(0,89.999)
for(let i=0;i<25000;i++)cam.pan(Math.sin(i/40)*9,8)
const [a,b,c]=cam.frame
near(m.dot(a,b),0);near(m.dot(b,c),0);near(m.dot(c,a),0);near(m.dot(m.cross(a,b),c),1)
cam.zoomBy(300);near(cam.zoom,64);cam.zoomBy(1e-4);near(cam.zoom,.65)
console.log("Camera anchors, pinch translation, antimeridian and orientation after 25,000 pole crossings passed")

import {spaceCamera} from "../web/navigation.js"
const view=spaceCamera()
view.resize(900,510)
view.fit([0,0,0],19000)
const earth=[0,0,0,6371],anchor=[554,206],point=view.hit(anchor,earth)
let screen=view.project(point)
near(screen.x,anchor[0]);near(screen.y,anchor[1])
view.zoomBy(3,anchor,[earth])
screen=view.project(point)
near(screen.x,anchor[0]);near(screen.y,anchor[1])
view.translate(anchor,[572,232],1.3,[earth])
screen=view.project(point)
near(screen.x,572);near(screen.y,232)
const delta=[384000,-200,300]
view.follow(delta)
screen=view.project(m.add(delta,point))
near(screen.x,572);near(screen.y,232)
view.fit([0,0,0],17000)
for(let i=0;i<7000;i++)view.orbit([438,207],[447,216])
near(m.dot(m.cross(...view.frame),view.frame[2]),1)
view.zoomBy(1e5,view.middle,[earth])
assert.ok(Math.hypot(...view.eye)>6371)
console.log("Perspective dolly, surface picking, pinch anchoring, moving target and trackball passed")
