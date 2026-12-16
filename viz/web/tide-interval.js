// Local replay for the public Tide gauge bounds fixture. The checked chart
// declares missing observation intervals over a dense synthetic input block.
// A missing observation and a row omitted by display sampling are distinct.
export const tideIntervalFormat="viz-lang:tide-interval@1"
export const tideFixtureId="abe6df8b3aeca7e0c588b4f845f4eb42780253a55578c4ec30c7bb86dbe4496b"
export const tideRowCount=86_400
const columns=["hour","level","lower","upper"]
const stride=columns.length
const units=Object.freeze({time:"h",level:"m",duration:"s"})

const littleEndian=new Uint8Array(new Uint32Array([1]).buffer)[0]===1
const fail=message=>Object.assign(new Error(message),{code:"E_TIDE_INTERVAL"})
const slot=index=>Number.isSafeInteger(index)&&index>=0&&index<tideRowCount

function interval(span){
  if(!Array.isArray(span)||span.length!==2||
    !slot(span[0])||!slot(span[1])||span[0]>span[1])
    throw fail("A tide interval needs two ordered original observation indices.")
  return [span[0],span[1]]
}
async function fixtureId(values){
  let bytes=new Uint8Array(values.buffer,values.byteOffset,values.byteLength)
  if(!littleEndian){
    bytes=new Uint8Array(values.byteLength)
    const target=new DataView(bytes.buffer)
    for(let i=0;i<values.length;i++)target.setFloat32(i*4,values[i],true)
  }
  if(!globalThis.crypto?.subtle)throw fail("SHA-256 is unavailable for this tide interval.")
  const digest=await globalThis.crypto.subtle.digest("SHA-256",bytes)
  return Array.from(new Uint8Array(digest),part=>part.toString(16).padStart(2,"0")).join("")
}

function displayReceipt(sampling){
  const rows=sampling?.source_rows
  if(!sampling||sampling.input_rows!==tideRowCount||sampling.projected_slots!==tideRowCount||
    !Array.isArray(rows)||rows.length!==sampling.retained_slots||rows.length>tideRowCount)
    throw fail("The display receipt does not describe the original tide slots.")
  let previous=-1
  for(const row of rows){
    if(!slot(row)||row<=previous)
      throw fail("The display receipt needs sorted, distinct original tide slots.")
    previous=row
  }
  const ranges=sampling.projected_gaps
  if(!Array.isArray(ranges)||ranges.length>tideRowCount)
    throw fail("The display receipt needs checked projected gap ranges.")
  let end=0
  const gaps=[]
  for(const range of ranges){
    if(!Array.isArray(range)||range.length!==2||!slot(range[0])||
      !Number.isSafeInteger(range[1])||range[0]<end||range[1]<=range[0]||range[1]>tideRowCount)
      throw fail("The display receipt needs sorted, nonoverlapping projected gap ranges.")
    end=range[1]
    gaps.push([range[0],end])
  }
  return {retained:Uint32Array.from(rows),gaps}
}

function firstAtOrAfter(rows,start){
  let first=0,last=rows.length
  while(first<last){
    const middle=(first+last)>>>1
    if(rows[middle]<start)first=middle+1
    else last=middle
  }
  return first
}

// The caller vouches for a public checked view of the catalogue, including
// its recording guard. A different display budget can use the same input
// receipt. The module separately verifies exact little-endian fixture bytes.
export async function prepareTideInterval(block,{publicView=false}={}){
  if(publicView!==true)throw fail("Tide interval links require the public checked fixture.")
  const {columns:actual,fields,values}=block??{}
  if(!Array.isArray(actual)||actual.length!==stride||
    !columns.every((name,i)=>name===actual[i]&&fields?.[name]?.unit===(i===0?"h":"m"))||
    !(values instanceof Float32Array)||values.length!==stride*tideRowCount)
    throw fail("The typed tide input schema differs from the public fixture.")
  // Copy before asynchronous hashing so external changes cannot mutate the
  // snapshots referenced by an already opened measurement.
  const original=new Float32Array(values)
  if(await fixtureId(original)!==tideFixtureId)
    throw fail("The typed tide input differs from the public fixture.")
  const displays=new WeakMap()
  const observation=(ordinal,column)=>({
    ordinal,timeHour:original[ordinal*stride],
    valueMetres:original[ordinal*stride+column],
  })

  function display(sampling){
    if(!sampling||typeof sampling!=="object")throw fail("Invalid tide display receipt.")
    if(displays.has(sampling))return displays.get(sampling)
    const {retained,gaps}=displayReceipt(sampling)
    // Keep the canonical schedule outside the interval loop. A new budget
    // changes membership, while identical projected ranges keep links stable.
    const prefix=JSON.stringify({format:tideIntervalFormat,data:tideFixtureId,gaps}).slice(0,-1)
    const encode=span=>prefix+',"interval":'+JSON.stringify(interval(span))+"}"
    const maxLinkLength=encode([tideRowCount-1,tideRowCount-1]).length
    function decode(text){
      if(text===null||text===undefined)return null
      let route
      try{if(typeof text==="string"&&text.length<=maxLinkLength)route=JSON.parse(text)}catch{}
      if(!route||typeof route!=="object"||encode(route.interval)!==text)
        throw fail("The tide interval link is invalid or the public fixture or recording schedule changed.")
      return interval(route.interval)
    }
    const initialSpan=()=>gaps.length?
      [Math.max(0,gaps[0][0]-1),Math.min(tideRowCount-1,gaps[0][1]+1)]:[0,60]
    function retainedIndex(ordinal){
      const index=firstAtOrAfter(retained,ordinal)
      return retained[index]===ordinal?index:-1
    }
    const handle=Object.freeze({encode,decode,initialSpan,retainedIndex,
      summarize:span=>summarize(span,retained,gaps)})
    displays.set(sampling,handle)
    return handle
  }

  function summarize(span,retained,gaps){
    const [from,to]=interval(span)
    let cursor=firstAtOrAfter(retained,from)
    let gap=0,last=gaps.length
    while(gap<last){
      const middle=(gap+last)>>>1
      if(gaps[middle][1]<=from)gap=middle+1
      else last=middle
    }
    let observedCount=0,missingCount=0,retainedCount=0,observedDurationSeconds=0
    let previousObserved=false,minimum=-1,maximum=-1,lowerMinimum=-1,upperMaximum=-1
    let start,end
    for(let ordinal=from;ordinal<=to;ordinal++){
      while(gap<gaps.length&&gaps[gap][1]<=ordinal)gap++
      const recorded=gap===gaps.length||ordinal<gaps[gap][0]
      const onDisplay=retained[cursor]===ordinal
      if(onDisplay)cursor++
      const offset=ordinal*stride
      const timeHour=original[offset]
      const level=original[offset+1]
      if(recorded){
        observedCount++
        if(onDisplay)retainedCount++
        if(previousObserved)observedDurationSeconds++
        if(minimum===-1||level<original[minimum*stride+1])minimum=ordinal
        if(maximum===-1||level>original[maximum*stride+1])maximum=ordinal
        if(lowerMinimum===-1||original[offset+2]<original[lowerMinimum*stride+2])lowerMinimum=ordinal
        if(upperMaximum===-1||original[offset+3]>original[upperMaximum*stride+3])upperMaximum=ordinal
      }else missingCount++
      previousObserved=recorded
      if(ordinal===from||ordinal===to){
        const endpoint={
          ordinal,timeHour,levelMetres:recorded?level:null,
          status:recorded?"observed":"missing",
          display:recorded?(onDisplay?"retained":"excluded"):null,
        }
        if(ordinal===from)start=endpoint
        if(ordinal===to)end=endpoint
      }
    }
    return {
      units,from:start,to:end,observedCount,missingCount,
      elapsedSeconds:to-from,observedDurationSeconds,
      display:{retained:retainedCount,excluded:observedCount-retainedCount},
      extrema:observedCount?{
        minimum:observation(minimum,1),maximum:observation(maximum,1),
        lowerMinimum:observation(lowerMinimum,2),upperMaximum:observation(upperMaximum,3),
      }:null,
    }
  }
  return Object.freeze({display})
}
