import assert from "node:assert/strict"
import {dotOrigins,movingDot} from "../web/dot-motion.js"

const update={duration_ms:320,easing:"smoothstep"}
function frame(keys,points,{kind="i64",column="specimen",series=[{points}],order,execution,
  interaction={select:true,key:column,update}}={}){
  const chart={kind:"scatter",interaction,selection_keys:{column,kind,values:keys},series,execution}
  const visible=order??points.flatMap((point,index)=>point?[index]:[])
  const hits=visible.map(index=>({
    series:0,index,pos:[...points[index],0],value:[...points[index],0],
  }))
  const dots=new Float32Array(hits.flatMap(hit=>[...hit.pos,0,4.25]))
  return {chart,scene:{spatial:false,hits,dots}}
}

const closest="9007199254740992",adjacent="9007199254740993",wide="9223372036854775807"
const before=frame([closest,adjacent,"-1",wide],[[10,20],[30,40],[50,60],null])
const after=frame(["0",adjacent,wide,closest,"-1"],[[90,92],[100,120],[7,8],[200,220],null],
  {order:[3,0,2,1]})
const origins=dotOrigins(before.chart,before.scene,after.chart,after.scene)
assert.ok(origins instanceof Float32Array)
assert.deepEqual(Array.from(origins),[10,20,90,92,7,8,30,40])
after.scene.dotOrigins=origins

const [nearest,newKey,formerGap,nextNearest]=after.scene.hits
assert.deepEqual(movingDot(after.scene,nearest),[200,220,0])
after.scene.dotProgress=0
assert.deepEqual(movingDot(after.scene,nearest),[10,20,0])
after.scene.dotProgress=.25
assert.deepEqual(movingDot(after.scene,nearest),[57.5,70,0])
assert.deepEqual(movingDot(after.scene,{...nextNearest}),[47.5,60,0])
assert.deepEqual(movingDot(after.scene,newKey),newKey.pos)
assert.deepEqual(movingDot(after.scene,formerGap),formerGap.pos)
const stale={...nearest,pos:[3,5,7]}
assert.deepEqual(movingDot(after.scene,stale),stale.pos)

const interruption=frame([closest,"-1",adjacent,wide],[[40,50],[70,80],[140,150],[9,10]])
const interruptedOrigins=dotOrigins(after.chart,after.scene,interruption.chart,interruption.scene)
assert.deepEqual(Array.from(interruptedOrigins),[57.5,70,70,80,47.5,60,7,8])
interruption.scene.dotOrigins=interruptedOrigins
interruption.scene.dotProgress=0
assert.deepEqual(movingDot(interruption.scene,interruption.scene.hits[0]),movingDot(after.scene,nearest))
assert.deepEqual(movingDot(interruption.scene,interruption.scene.hits[2]),movingDot(after.scene,nextNearest))
interruption.scene.dotProgress=1
assert.deepEqual(movingDot(interruption.scene,interruption.scene.hits[0]),[40,50,0])

const unchangedDestinations=frame([adjacent,closest,"1"],[[30,40],[10,20],[5,5]])
assert.equal(dotOrigins(before.chart,before.scene,unchangedDestinations.chart,unchangedDestinations.scene),null)
const onlyRemoved=frame([adjacent,closest],[[30,40],[10,20]])
assert.equal(dotOrigins(before.chart,before.scene,onlyRemoved.chart,onlyRemoved.scene),null)
const disjoint=frame(["0","1"],[[14,4],null])
assert.equal(dotOrigins(before.chart,before.scene,disjoint.chart,disjoint.scene),null)
const noDots=frame([closest],[null])
assert.equal(dotOrigins(before.chart,before.scene,noDots.chart,noDots.scene),null)

const stringA=frame(["42","0042","é","e\u{301}",""],[[1,2],[3,4],[5,6],[7,8],[9,10]],{kind:"string"})
const stringB=frame(["e\u{301}","","42","0042","é"],[[41,42],[43,44],[45,46],[47,48],[49,50]],{kind:"string"})
assert.deepEqual(Array.from(dotOrigins(stringA.chart,stringA.scene,stringB.chart,stringB.scene)),[7,8,9,10,1,2,3,4,5,6])
assert.equal(dotOrigins(before.chart,before.scene,stringB.chart,stringB.scene),null)

function refused(change){
  const next=frame([closest,adjacent],[[80,90],[100,110]])
  change(next.chart,next.scene)
  assert.equal(dotOrigins(before.chart,before.scene,next.chart,next.scene),null)
}
for(const key of [1,1n,null,closest]){
  refused(chart=>{chart.selection_keys.values[1]=key})
}
for(const change of [
  chart=>{chart.kind="line"},
  chart=>{chart.series=[null]},
  chart=>{chart.series.push({points:[[0,0]]})},
  chart=>{chart.resident={}},
  chart=>{chart.facets=[{}]},
  chart=>{chart.execution={sampling:{}}},
  chart=>{chart.execution={id:"incompatible",name:"different"}},
  chart=>{chart.execution={target:"WebGPU compute"}},
  chart=>{chart.interaction.update=undefined},
  chart=>{chart.interaction.update={duration_ms:0,easing:"linear"}},
  chart=>{chart.interaction.update={duration_ms:320,easing:"spring"}},
  chart=>{chart.interaction.key="other"},
  chart=>{chart.selection_keys.column="other"},
  chart=>{chart.selection_keys.values.length=50_001},
  (_,scene)=>{scene.spatial=true},
  (_,scene)=>{scene.dots[2]=NaN},
  (_,scene)=>{scene.hits[1].index=scene.hits[0].index},
  (_,scene)=>{scene.hits[0].pos[1]+=1},
  (_,scene)=>{scene.hits[0].bounds=[0,0,10,10]},
  (_,scene)=>{scene.dots=scene.dots.subarray(1)},
])refused(change)
assert.equal(dotOrigins(before.chart,before.scene,before.chart,after.scene),null)
assert.equal(movingDot(before.scene,nearest),nearest.pos)

// A chart can opt in after an existing static keyed scatter. Positions are
// still tied to the same checked name and definition when metadata is present.
const definition={name:"readings",id:"checked"}
const staticChart=frame([closest],[[11,21]],{
  execution:definition,interaction:{select:true,key:"specimen"},
})
const optedIn=frame([closest],[[15,25]],{execution:{...definition}})
assert.deepEqual(Array.from(dotOrigins(staticChart.chart,staticChart.scene,optedIn.chart,optedIn.scene)),[11,21])
optedIn.chart.execution.id="edited"
assert.equal(dotOrigins(staticChart.chart,staticChart.scene,optedIn.chart,optedIn.scene),null)

// The JSON form of a hit can contain a shortest decimal spelling of an
// f32, while its parallel packed dot has the full Float32Array value in JS.
const decimal=frame([closest],[[.1,20.2]])
const decimalNext=frame([closest],[[115.66,122.03]])
assert.notEqual(decimal.scene.hits[0].pos[0],decimal.scene.dots[0])
const decimalOrigins=dotOrigins(decimal.chart,decimal.scene,decimalNext.chart,decimalNext.scene)
assert.deepEqual(Array.from(decimalOrigins),[Math.fround(.1),Math.fround(20.2)])
decimalNext.scene.dotOrigins=decimalOrigins
decimalNext.scene.dotProgress=.6
const current=movingDot(decimalNext.scene,decimalNext.scene.hits[0])
assert.deepEqual(current,[0,1].map(i=>Math.fround(decimalOrigins[i]+(decimalNext.scene.dots[i]-decimalOrigins[i])*Math.fround(.6))).concat(0))
const decimalEnd=frame([closest],[[.514,7.58]])
assert.deepEqual(Array.from(dotOrigins(decimalNext.chart,decimalNext.scene,decimalEnd.chart,decimalEnd.scene)),current.slice(0,2))

// Maximum allowed rows, many gaps and reordered original indices. Once
// prepared, lookups must not scan the hits array or revisit key values.
const count=50_000
const keys=Array.from({length:count},(_,i)=>String(i))
const source=frame(keys,keys.map((_,i)=>i%3===0?null:[i%512,40]))
const reordered=frame(keys.toReversed(),keys.map((_,i)=>i%3===0?null:[i%512,80]))
const full=dotOrigins(source.chart,source.scene,reordered.chart,reordered.scene)
assert.equal(full.byteLength,reordered.scene.hits.length*8)
reordered.scene.dotOrigins=full
reordered.scene.dotProgress=.5
reordered.scene.hits.find=()=>assert.fail("movingDot must not find a row by scan")
reordered.scene.hits.indexOf=()=>assert.fail("movingDot must not find a row by scan")
Object.defineProperty(reordered.chart.selection_keys,"values",{get(){assert.fail("movingDot must not revisit keys")}})
for(let i=0;i<17;i++){
  const hit=reordered.scene.hits[(i*911)%reordered.scene.hits.length]
  const row=count-1-hit.index
  const expected=row%3===0?hit.pos:[(row%512+hit.pos[0])/2,60,0]
  assert.deepEqual(movingDot(reordered.scene,hit),expected)
}
console.log("Keyed scatter motion origins, gaps, exact key parity, interruption and bounded lookup passed")
