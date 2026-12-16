import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {prepareTideInterval,tideFixtureId,tideIntervalFormat,tideRowCount} from "../web/tide-interval.js"

const catalogue=process.env.VIZ_TIDE_CATALOGUE
  ?pathToFileURL(resolve(process.env.VIZ_TIDE_CATALOGUE))
  :new URL("../web/samples.js",import.meta.url)
const {samples}=await import(catalogue)
const block=samples.find(sample=>sample.name==="tide_watch").typed()
const checked=await prepareTideInterval(block,{publicView:true})

const hash=createHash("sha256")
const word=Buffer.alloc(4)
for(const value of block.values){
  word.writeFloatLE(value)
  hash.update(word)
}
assert.equal(hash.digest("hex"),tideFixtureId)
assert.equal(tideRowCount,24*3600)
const scalar=(row,column)=>block.values[4*row+column]
const gaps=[[25_200,26_100],[55_800,57_600]]
const receipt=(rows,projected_gaps=gaps)=>({
  input_rows:tideRowCount,projected_slots:tideRowCount,retained_slots:rows.length,source_rows:rows,projected_gaps,
})
const display=checked.display(receipt([]))

const gapIn=(ordinal)=> {
  const hour=ordinal/3600
  return (hour>=7&&hour<7.25)||(hour>=15.5&&hour<16)
}
const expected=(from,to)=>{
  const rows=Array.from({length:to-from+1},(_,i)=>from+i)
  const observed=rows.filter(row=>!gapIn(row))
  const rank=(column,sign)=>observed.toSorted((a,b)=>sign*(scalar(a,column)-scalar(b,column)))[0]
  const original=(ordinal,column)=>({ordinal,timeHour:scalar(ordinal,0),valueMetres:scalar(ordinal,column)})
  let elapsed=0
  for(const row of observed)if(row>from&&!gapIn(row-1))elapsed++
  const extrema=observed.length?{
    minimum:original(rank(1,1),1),maximum:original(rank(1,-1),1),
    lowerMinimum:original(rank(2,1),2),upperMaximum:original(rank(3,-1),3),
  }:null
  return {observedCount:observed.length,missingCount:rows.length-observed.length,observedDurationSeconds:elapsed,extrema}
}
function checkInterval(pair){
  const [from,to]=pair
  const actual=display.summarize(pair)
  assert.deepEqual(actual.units,{time:"h",level:"m",duration:"s"})
  assert.equal(actual.elapsedSeconds,to-from)
  for(const [field,value] of Object.entries(expected(from,to)))assert.deepEqual(actual[field],value)
  for(const [end,row] of [[actual.from,from],[actual.to,to]]){
    assert.equal(end.ordinal,row)
    assert.equal(end.timeHour,scalar(row,0))
    assert.equal(end.status,gapIn(row)?"missing":"observed")
    assert.equal(end.levelMetres,gapIn(row)?null:scalar(row,1))
    assert.equal(end.display,gapIn(row)?null:"excluded")
  }
  return actual
}
for(const pair of [[0,0],[25_199,26_101],[25_200,25_200],[26_099,26_099],
  [55_799,57_601],[55_800,57_599],[57_600,57_600],[0,tideRowCount-1]])checkInterval(pair)
const whole=checkInterval([0,tideRowCount-1])
assert.equal(whole.missingCount,2_700)
assert.equal(whole.observedCount,83_700)
assert.equal(whole.observedDurationSeconds,83_697)
assert.equal(whole.extrema.maximum.ordinal,19_647)
assert.equal(whole.extrema.lowerMinimum.ordinal,38_243)
assert.equal(whole.extrema.upperMaximum.ordinal,19_647)
assert.equal(checkInterval([62_560,62_580]).extrema.upperMaximum.ordinal,62_571)
const entirelyMissing=checkInterval([25_201,26_098])
assert.equal(entirelyMissing.observedDurationSeconds,0)
assert.equal(entirelyMissing.extrema,null)
assert.equal(display.summarize([25_199,26_100]).observedDurationSeconds,0)

const span=[25_199,26_101]
const sparse=checked.display(receipt([1,25_199,25_200,26_100,tideRowCount-1])).summarize(span)
assert.deepEqual(sparse.display,{retained:2,excluded:1})
assert.equal(sparse.from.display,"retained")
assert.equal(sparse.to.display,"excluded")
const denseDisplay=checked.display(receipt([25_199,25_200,26_100,26_101]))
const denser=denseDisplay.summarize(span)
assert.deepEqual(denser.display,{retained:3,excluded:0})
assert.equal(denser.to.display,"retained")
assert.deepEqual(denser.extrema,sparse.extrema)
assert.equal(denser.observedDurationSeconds,sparse.observedDurationSeconds)
const missingEndpoint=checked.display(receipt([25_200,26_100])).summarize([25_200,26_100])
assert.equal(missingEndpoint.from.status,"missing")
assert.equal(missingEndpoint.from.display,null)
assert.equal(missingEndpoint.from.levelMetres,null)
assert.deepEqual(missingEndpoint.display,{retained:1,excluded:0})
for(const bad of [
  receipt([2,2]),receipt([2,1]),receipt([-1]),receipt([tideRowCount]),receipt([.5]),
  {...receipt([1]),input_rows:1},{...receipt([1]),projected_slots:1},{...receipt([1]),retained_slots:2},
  {...receipt([]),projected_gaps:undefined},
  receipt([],null),receipt([],[null]),receipt([],[[1]]),receipt([],[[1,1]]),
  receipt([],[[1.5,2]]),receipt([],[[0,1.5]]),receipt([],[[0,tideRowCount+1]]),
  receipt([],[[-1,2]]),receipt([],[[5,8],[2,4]]),receipt([],[[0,5],[4,6]]),
])
  assert.throws(()=>checked.display(bad),{code:"E_TIDE_INTERVAL"})

const encoded=display.encode(span)
const payload=JSON.parse(encoded)
assert.deepEqual(payload,{format:tideIntervalFormat,data:tideFixtureId,gaps,interval:span})
assert.deepEqual(display.decode(encoded),span)
assert.equal(denseDisplay.encode(span),encoded,"the budget must not change a public link")
assert.deepEqual(display.initialSpan(),span)
assert.equal(denseDisplay.retainedIndex(25_199),0)
assert.equal(denseDisplay.retainedIndex(25_201),-1)
const changedReceipt=receipt([25_199,25_200],[[25_201,26_100],[55_800,57_600]])
const changedDisplay=checked.display(changedReceipt)
assert.throws(()=>changedDisplay.decode(encoded),{code:"E_TIDE_INTERVAL"})
assert.throws(()=>display.decode(changedDisplay.encode(span)),{code:"E_TIDE_INTERVAL"})
const shifted=changedDisplay.summarize(span)
assert.equal(shifted.observedCount,sparse.observedCount+1)
assert.equal(shifted.missingCount,sparse.missingCount-1)
assert.equal(shifted.observedDurationSeconds,sparse.observedDurationSeconds+1)
assert.equal(changedDisplay.summarize([25_200,25_200]).from.levelMetres,scalar(25_200,1))
const pinned=changedDisplay.encode(span)
changedReceipt.projected_gaps[0][0]=1
changedReceipt.source_rows[0]=0
assert.equal(changedDisplay.encode(span),pinned,"the checked schedule copy must be immutable")
assert.equal(changedDisplay.retainedIndex(25_199),0,"the checked display index copy must be immutable")
assert.strictEqual(checked.display(changedReceipt),changedDisplay)
const gapless=checked.display(receipt([],[])).summarize([0,tideRowCount-1])
assert.equal(gapless.observedCount,tideRowCount)
assert.equal(gapless.observedDurationSeconds,tideRowCount-1)
assert.equal(gapless.missingCount,0)
assert.equal(display.decode(null),null)
assert.equal(display.decode(undefined),null)
assert.deepEqual(display.decode(display.encode([25_200,25_200])),[25_200,25_200])
for(const invalid of [
  "", "{", "null", encoded+" ",
  JSON.stringify({...payload,data:"0".repeat(64)}),
  JSON.stringify({...payload,format:"viz-lang:tide-interval@2"}),
  JSON.stringify({...payload,gaps:[[25_199,26_100],[55_800,57_600]]}),
  JSON.stringify({...payload,gaps:gaps.toReversed()}),
  JSON.stringify({format:tideIntervalFormat,data:tideFixtureId,interval:span}),
  JSON.stringify({...payload,private:"some private information"}),
  JSON.stringify({...payload,interval:[span[1],span[0]]}),
  JSON.stringify({...payload,interval:[0,tideRowCount]}),
  JSON.stringify({...payload,interval:[0,null]}),
  JSON.stringify({...payload,interval:[0]}),
  encoded.replace('"data":','"data":"stale","data":'),
])
  assert.throws(()=>display.decode(invalid),{code:"E_TIDE_INTERVAL"})
assert.throws(()=>display.encode([1,0]),{code:"E_TIDE_INTERVAL"})
await assert.rejects(prepareTideInterval(block),{code:"E_TIDE_INTERVAL"})
await assert.rejects(prepareTideInterval({...block,columns:["hour","lower","level","upper"]},{publicView:true}),
  {code:"E_TIDE_INTERVAL"})
await assert.rejects(prepareTideInterval({...block,fields:{...block.fields,level:{unit:"cm"}}},{publicView:true}),
  {code:"E_TIDE_INTERVAL"})
const changed={...block,values:new Float32Array(block.values)}
changed.values[25_200*4+1]+=1
await assert.rejects(prepareTideInterval(changed,{publicView:true}),{code:"E_TIDE_INTERVAL"})

const originalLevel=display.summarize([0,0]).from.levelMetres
block.values[1]+=50
assert.equal(display.summarize([0,0]).from.levelMetres,originalLevel)
console.log("Public tide interval pins, original extrema, disconnected duration, missing endpoints and display budgets passed")
