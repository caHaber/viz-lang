// Read the published examples as a consumer. The expectation code below
// uses the original rows and independent numerical oracles.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {createRuntime} from "../web/engine.js"

const galleryURL=new URL("../../target/viz/gallery.json",import.meta.url)
const index=JSON.parse(readFileSync(galleryURL,"utf8"))
const runtime=await createRuntime(readFileSync(new URL("viz.wasm",galleryURL)),{compute:"wasm"})
const studies=new Map(index.examples.map(example=>[example.id,example]))
const iris=JSON.parse(readFileSync(new URL("../examples/iris.json",import.meta.url),"utf8"))
const latency=JSON.parse(readFileSync(new URL("../../examples/statistics/latency.json",import.meta.url),"utf8"))
const native=process.argv[2]
const dimensions=[960,560]

function study(name,kind,suffix) {
  const example=studies.get("studio-"+name)
  assert.ok(example, "missing gallery study "+name)
  assert.equal(example.programs.length,1)
  const entry=example.programs[0]
  assert.equal(entry.name,name)
  assert.equal(entry.mark,kind)
  const checked=runtime.compiler.check(entry.source)
  assert.equal(checked.checker,index.checker,name)
  assert.equal(checked.definitions[name].id,entry.id,name)
  const asset=example.assets.find(asset=>asset.href.endsWith(suffix))
  assert.ok(asset, "missing original data for "+name)
  return {example,entry,raw:readFileSync(new URL(asset.href,galleryURL))}
}

function near(actual,expected,tolerance,context){
  assert.ok(Number.isFinite(actual) && Math.abs(actual-expected)<=tolerance,
    `${context}: got ${actual}, expected ${expected} ± ${tolerance}`)
}

function mean(values){ return values.reduce((sum,value)=>sum+value,0)/values.length }
function sampleSD(values){
  const center=mean(values)
  return Math.sqrt(values.reduce((s,v)=>s+(v-center)**2,0)/(values.length-1))
}

async function reference(entry,rows) {
  const chart=await runtime.prepare(entry.source,entry.name,rows)
  assert.equal(chart.execution.target,"Wasm")
  return chart
}

function sceneFor(chart,hitCount){
  const scene=runtime.layout(chart,...dimensions)
  assert.equal(scene.hits.length,hitCount)
  assert.ok(scene.hits.every(hit=>hit.pos.every(Number.isFinite)))
  assert.ok(scene.ranges.flat().every(Number.isFinite))
  return scene
}

async function checkMeanError(){
  const {example,entry,raw}=study("mean_error","interval",".json")
  const rows=JSON.parse(raw)
  assert.deepEqual(rows,iris)
  assert.match(example.context,/Fisher.*Iris.*UCI.*CC BY 4\.0/s)
  assert.equal(rows.length,150)
  const species=["setosa","versicolor","virginica"]
  const values=species.map(name=>iris.filter(row=>row.species===name).map(row=>row.petal))
  assert.deepEqual(values.map(group=>group.length),[50,50,50])
  const sorted=values.map((group,i)=>({species:species[i],mean:mean(group),se:sampleSD(group)/Math.sqrt(group.length)}))
    .sort((a,b)=>a.mean-b.mean)
  const chart=await reference(entry,rows)
  assert.deepEqual(chart.axes,["Species","Length (cm)",""])
  assert.deepEqual(chart.categories,sorted.map(group=>group.species))
  assert.deepEqual(chart.execution.groups,[50,50,50])
  assert.equal(chart.series[0].name,"Mean ± SE")
  const scene=sceneFor(chart,3)
  for(let i=0;i<sorted.length;i++){
    const [slot,center,halfWidth]=chart.series[0].points[i]
    assert.equal(slot,i)
    near(center,sorted[i].mean,1e-12,"mean "+sorted[i].species)
    near(halfWidth,sorted[i].se,1e-12,"standard error "+sorted[i].species)
    assert.ok(halfWidth>0 && halfWidth<sampleSD(values[species.indexOf(sorted[i].species)]))
    assert.ok(scene.ranges[1][0]<=center-halfWidth && scene.ranges[1][1]>=center+halfWidth)
  }
}

async function checkExtrema(){
  const {example,entry,raw}=study("extrema","interval",".json")
  assert.deepEqual(JSON.parse(raw),iris)
  assert.match(example.context,/Fisher.*Iris.*UCI.*CC BY 4\.0/s)
  for(const id of ["stats::minimum_pair","stats::maximum_pair"])assert.ok(example.library.includes(id))
  const chart=await reference(entry,iris),scene=sceneFor(chart,3)
  assert.deepEqual(chart.categories,["setosa","versicolor","virginica"])
  assert.deepEqual(chart.execution.groups,[50,50,50])
  assert.deepEqual(chart.axes,["Species","Length (cm)",""])
  for(const [i,name] of chart.categories.entries()){
    const values=iris.filter(r=>r.species===name).map(r=>r.petal).sort((a,b)=>a-b)
    const [slot,midpoint,half]=chart.series[0].points[i]
    assert.equal(slot,i)
    near(midpoint-half,values[0],1e-12,"shortest petal of "+name)
    near(midpoint+half,values.at(-1),1e-12,"longest petal of "+name)
    assert.ok(scene.ranges[1][0]<=values[0]&&scene.ranges[1][1]>=values.at(-1))
  }
}

async function checkIrisScores(){
  const {example,entry,raw}=study("iris_scores","scatter",".json")
  const rows=JSON.parse(raw)
  assert.deepEqual(rows,iris)
  assert.match(example.context,/Fisher.*Iris.*UCI.*CC BY 4\.0/s)
  assert.deepEqual(entry.units,["SD","SD",""])
  const species=["setosa","versicolor","virginica"]
  const limits=["sepal","petal"].map(column=>{
    const values=iris.map(row=>row[column])
    return [mean(values),sampleSD(values)]
  })
  const chart=await reference(entry,rows)
  assert.deepEqual(chart.axes,["Sepal length (SD)","Petal length (SD)",""])
  assert.deepEqual(chart.series.map(series=>series.points.filter(Boolean).length),[50,50,50])
  assert.equal(chart.series.length,3)
  const scores=rows.map((row,index)=>{
    const visible=species.indexOf(row.species)
    for(let series=0;series<chart.series.length;series++){
      if(series!==visible)assert.equal(chart.series[series].points[index],null)
    }
    const point=chart.series[visible].points[index]
    for(const [i,column] of ["sepal","petal"].entries()){
      const [center,sd]=limits[i]
      near(point[i],(row[column]-center)/sd,1e-12,`${column} score for Iris row ${index}`)
    }
    return point
  })
  for(const axis of [0,1]){
    near(mean(scores.map(p=>p[axis])),0,1e-12,"pooled standardized mean")
    near(sampleSD(scores.map(p=>p[axis])),1,1e-12,"pooled standardized sample spread")
  }
  sceneFor(chart,150)
  const setosa=rows.filter(row=>row.species==="setosa")
  const filtered=await reference(entry,setosa)
  assert.deepEqual(filtered.series[0].points,chart.series[0].points.filter(Boolean))
}

async function checkCalibration(){
  const {entry,raw}=study("calibration","line",".json")
  const rows=JSON.parse(raw)
  assert.equal(rows.length,241)
  assert.deepEqual(entry.units,["s","°C",""])
  const chart=await reference(entry,rows)
  assert.deepEqual(chart.axes,["Elapsed time (s)","Temperature (°C)",""])
  assert.deepEqual(chart.series.map(series=>series.name),["Linear estimate","Limited dial"])
  let below=0,above=0
  for(const [i,[second,voltage]] of rows.entries()){
    assert.equal(second,i)
    const estimate=(voltage-.5)*25-20
    const [linear,limited]=chart.series.map(series=>series.points[i])
    assert.equal(linear[0],second)
    assert.equal(limited[0],second)
    near(linear[1],estimate,1e-10,"linear calibration")
    near(limited[1],Math.min(80,Math.max(-20,estimate)),1e-10,"limited calibration")
    if(voltage<.5){ assert.equal(limited[1],-20); below++ }
    if(voltage>4.5){ assert.equal(limited[1],80); above++ }
  }
  assert.ok(below>0&&above>0)
  sceneFor(chart,rows.length*2)
  const anchors=await reference(entry,[[0,.5],[1,2.5],[2,4.5]])
  for(const series of anchors.series)assert.deepEqual(series.points.map(point=>point[1]),[-20,30,80])
}

async function checkLatencyBands(){
  const {entry,raw}=study("latency_classes","bar",".json")
  const rows=JSON.parse(raw)
  assert.deepEqual(rows,latency)
  assert.equal(rows.length,36)
  const chart=await reference(entry,rows)
  assert.deepEqual(chart.axes,["Observation","100 ms band",""])
  assert.equal(chart.series[0].name,"Band")
  assert.deepEqual(chart.series[0].points,rows.map(([sample,value])=>[sample,Math.max(1,Math.min(10,1+Math.floor(value/100))),0]))
  assert.equal(chart.series[0].points[7][1],10)
  assert.equal(chart.series[0].points[15][1],10)
  sceneFor(chart,rows.length)
  const edges=[-1,0,99,100,899,900,999,1000,1001]
  const boundaries=await reference(entry,edges.map((ms,i)=>[i,ms]))
  assert.deepEqual(boundaries.series[0].points.map(p=>p[1]),[1,1,1,2,9,10,10,10,10])
}

async function checkOrbitDepth(){
  const {entry,raw}=study("orbit_depth","line",".json")
  const rows=JSON.parse(raw)
  assert.equal(rows.length,513)
  assert.deepEqual(entry.units,["days","km",""])
  assert.deepEqual(rows[0],[0,363296.44,0,0])
  assert.deepEqual(rows.at(-1),[27.32166,363296.44,0,0])
  const chart=await reference(entry,rows)
  assert.deepEqual(chart.axes,["Model time (days)","Distance difference (km)",""])
  assert.ok(rows.some(row=>row[3]>30000)&&rows.some(row=>row[3]<-30000))
  const series=chart.series[0].points
  const depths=[]
  for(const [i,[day,x,y,z]] of rows.entries()){
    near(day,27.32166*i/512,1e-12,"elapsed model day")
    const full=Math.hypot(x,y,z), projected=Math.hypot(x,y)
    assert.ok(full>350000&&full<410000)
    const expected=z*z/(full+projected) // Stable rationalization of the radius difference.
    assert.equal(series[i][0],day)
    assert.ok(series[i][1]>=0)
    near(series[i][1],expected,1e-8,"lost orbit depth at sample "+i)
    depths.push(series[i][1])
  }
  assert.equal(depths[0],0)
  assert.equal(depths.at(-1),0)
  assert.ok(new Set(depths.map(depth=>depth.toFixed(6))).size>200 && Math.max(...depths)>1500)
  const scene=sceneFor(chart,rows.length)
  assert.ok(scene.ranges[1][0]<=0&&scene.ranges[1][1]>=Math.max(...depths))
}

function tideValue(i){
  const hour=i/3600
  const tidal=Math.sin(2*Math.PI/12.42*(hour-2))
  const base=1.6+.94*tidal+.19*Math.sin(Math.PI/12*(hour+1))+.028*Math.sin(.031*i)
  const width=.13+.21*tidal*tidal+.038*Math.cos(.0018*i)
  const center=Math.fround(base+(i===19647?.88:0))
  return [Math.fround(hour),center,Math.fround(base-width-(i===38243?.93:0)),
    Math.fround(center+width+(i===62571?1.12:0))]
}

async function checkTideWindow(){
  const {example,entry,raw}=study("tide_window","line",".json")
  assert.deepEqual(entry.units,["min","m",""])
  assert.match(example.context,/synthetic/i)
  const rows=JSON.parse(raw)
  assert.equal(rows.length,31)
  const full=study("tide_watch","line",".arrows")
  // Re-read the original Arrow range with a checked budget that preserves
  // every in-window reading. Use source ordinals to compare exact f32 values.
  const probe=`chart window(hour:f64, level:f64, lower:f64, upper:f64) {
    missing gap;
    sample minmax(8192);
    rows |> filter(hour >= 6.5 && hour <= 8.0 && (hour < 7.0 || hour >= 7.25))
      |> line(hour, level);
  }`
  const gauge=await runtime.prepareArrow(probe,"window",full.raw)
  const points=gauge.series[0].points
  const readings=new Map(gauge.execution.sampling.source_rows.map((second,i)=>[second,points[i]?.[1]??null]))
  assert.equal(points.filter(Boolean).length,4501)
  for(const [index,row] of rows.entries()){
    const second=23400+180*index
    const missing=second>=25200&&second<26100
    assert.deepEqual(row,[index*3,missing?null:tideValue(second)[1]])
    assert.equal(row[1],readings.get(second)??null)
  }
  const chart=await reference(entry,rows)
  assert.deepEqual(chart.frame_times,rows.map(row=>row[0]))
  assert.deepEqual(chart.interaction.timeline,{column:"minute",period_ms:550})
  assert.equal(chart.series[0].points.filter(point=>point===null).length,5)
  const scene=sceneFor(chart,26)
  assert.deepEqual(scene.guides.map(({label,visibility})=>[label,visibility]),
    [["Reference","visible"],["Gauge offline","visible"]])
}

async function checkTideWatch(){
  const {example,entry,raw}=study("tide_watch","line",".arrows")
  assert.deepEqual(entry.units,["h","m",""])
  assert.match(example.context,/synthetic/i)
  const metadata=await runtime.inspectArrow(raw)
  assert.equal(metadata.rows,86400)
  assert.deepEqual(metadata.columns.map(column=>[column.name,column.metadata.unit]),
    [["hour","h"],["level","m"],["lower","m"],["upper","m"]])
  const chart=await runtime.prepareArrow(entry.source,entry.name,raw)
  assert.equal(chart.execution.target,"Wasm")
  assert.equal(chart.execution.transfers.readback,0)
  assert.deepEqual(chart.axes,["Time from midnight (h)","Water level (m)",""])
  const receipt=chart.execution.sampling
  const retained=receipt.source_rows
  assert.equal(receipt.preserves_uncertainty,true)
  assert.equal(receipt.input_rows,86400)
  assert.equal(receipt.projected_slots,86400)
  assert.equal(receipt.budget,1024)
  assert.ok(retained.length<=receipt.budget)
  assert.ok(retained.every((value,index)=>index===0||value>retained[index-1]))
  const runs=[[0,25200],[26100,55800],[57600,86400]]
  const required=new Set([19647,38243,62571])
  for(const [start,end] of runs){
    required.add(start)
    required.add(end-1)
    const best=[start,start,start,start]
    const ordinals=[1,1,2,3]
    for(let i=start+1;i<end;i++){
      const row=tideValue(i)
      for(let j=0;j<best.length;j++){
        const column=ordinals[j], prior=tideValue(best[j])[column]
        if((j%2===0&&row[column]<prior)||(j%2===1&&row[column]>prior))best[j]=i
      }
    }
    for(const row of best)required.add(row)
  }
  for(const row of required)assert.ok(retained.includes(row),"missing tide envelope source row "+row)
  const gaps=retained.filter((_,slot)=>chart.series[0].points[slot]===null)
  assert.deepEqual(gaps,[25200,55800])
  assert.equal(receipt.gap_slots,gaps.length)
  assert.equal(chart.uncertainty.length,retained.length)
  for(const [slot,row] of retained.entries()){
    if(gaps.includes(row)){
      assert.equal(chart.uncertainty[slot],null)
      continue
    }
    const expected=tideValue(row)
    const actual=[...chart.series[0].points[slot].slice(0,2),...chart.uncertainty[slot]]
    for(let i=0;i<actual.length;i++)near(actual[i],expected[i],1e-6,`tide row ${row}, field ${i}`)
    assert.ok(actual[2]<=actual[1]&&actual[1]<=actual[3])
  }
  const scene=sceneFor(chart,retained.length-gaps.length)
  assert.ok(scene.ranges[1][0]<=Math.min(...chart.uncertainty.filter(Boolean).map(bound=>bound[0])))
  assert.ok(scene.ranges[1][1]>=Math.max(...chart.uncertainty.filter(Boolean).map(bound=>bound[1])))
}

try{
  await checkMeanError()
  await checkExtrema()
  await checkIrisScores()
  await checkCalibration()
  await checkLatencyBands()
  await checkOrbitDepth()
  await checkTideWatch()
  await checkTideWindow()
  if(native){
    for(const example of index.examples){
      const reply=JSON.parse(execFileSync(native,["gallery",fileURLToPath(galleryURL),example.id,"--assets"],
        {encoding:"utf8",maxBuffer:4<<20}))
      assert.equal(reply.checker,index.checker)
      assert.equal(reply.example.id,example.id)
      assert.equal(reply.verification.programs_checked,example.programs.length)
      assert.equal(reply.verification.assets_checked,example.assets.length)
      assert.equal(reply.verification.execution,example.id==="gauges"?"cpu_time_alignment":"none")
    }
    console.log(`Native source and asset checks passed for ${index.examples.length} gallery studies`)
  }
  console.log("Independent numeric and scene checks passed for eight gallery examples")
}finally{runtime.destroy()}
