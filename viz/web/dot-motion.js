// Checked single-series scatter layouts emit one dot per hit in the same
// order. Hit.index is the original row ordinal, including skipped gaps.
const DOT_WORDS=5
const MAX_PAIRS=50_000
const indices=new WeakMap()

function scatterKeys(chart,scene){
  const interaction=chart?.interaction
  const keys=chart?.selection_keys
  if(chart?.kind!=="scatter"||interaction?.select!==true||!scene||
    chart.resident||scene.resident||scene.spatial||chart.facets?.length||chart.facet_count||
    chart.uncertainty||chart.has_uncertainty||chart.execution?.sampling||
    chart.execution?.target==="WebGPU compute"||chart.series?.length!==1||
    typeof interaction.key!=="string"||!interaction.key||keys?.column!==interaction.key||
    (keys.kind!=="i64"&&keys.kind!=="string")||!Array.isArray(keys.values)||keys.values.length>MAX_PAIRS||
    chart.series[0]?.points?.length!==keys.values.length||
    !Array.isArray(scene.hits)||!(scene.dots instanceof Float32Array)||
    scene.hits.length>keys.values.length||scene.dots.length!==scene.hits.length*DOT_WORDS)return null
  return keys
}

function keyedRows(keys){
  // Key spellings are checked when the chart is materialized. Here they
  // stay opaque strings, with no coercion or merging of duplicate entries.
  const rows=new Map()
  for(let row=0;row<keys.values.length;row++){
    const key=keys.values[row]
    if(typeof key!=="string"||rows.has(key))return null
    rows.set(key,row)
  }
  return rows
}

function layoutIndex(chart,scene,length){
  const slots=new Int32Array(length).fill(-1)
  for(let dot=0;dot<scene.hits.length;dot++){
    const hit=scene.hits[dot]
    const row=hit?.index
    if(hit?.series!==0||!Number.isInteger(row)||row<0||row>=length||
      slots[row]!==-1||chart.series[0].points[row]==null||hit.bounds)return null
    const offset=dot*DOT_WORDS
    for(let axis=0;axis<3;axis++){
      const position=hit.pos?.[axis]
      const packed=scene.dots[offset+axis]
      if(!Number.isFinite(position)||!Number.isFinite(packed)||packed!==Math.fround(position))return null
    }
    slots[row]=dot
  }
  return slots
}

function motion(scene){
  const origins=scene.dotOrigins
  const progress=scene.dotProgress
  if(!(origins instanceof Float32Array)||origins.length!==scene.hits.length*2||
     !Number.isFinite(progress)||progress<0||progress>=1)return null
  // The draw uniform uses a Float32 progress value. The caller already eased it.
  return {origins,progress:Math.fround(progress)}
}

function interpolate(origin,target,progress){
  if(!Number.isFinite(origin))return target
  if(progress===0)return origin
  if(progress===1)return target
  return Math.fround(origin+(target-origin)*progress)
}

/** Prepare origins in the next scene's dot order. The caller attaches the
 * result as nextScene.dotOrigins and updates only dotProgress while drawing. */
export function dotOrigins(previousChart,previousScene,nextChart,nextScene){
  const update=nextChart?.interaction?.update
  if(!Number.isInteger(update?.duration_ms)||update.duration_ms<1||update.duration_ms>10000||
    (update.easing!=="linear"&&update.easing!=="smoothstep")||previousChart===nextChart||
    previousChart?.execution?.name!==nextChart?.execution?.name||
    previousChart?.execution?.id!==nextChart?.execution?.id)return null
  const before=scatterKeys(previousChart,previousScene)
  const after=scatterKeys(nextChart,nextScene)
  if(!before||!after||before.column!==after.column||before.kind!==after.kind)return null
  const priorRows=keyedRows(before)
  if(!priorRows||!keyedRows(after))return null
  const priorSlots=layoutIndex(previousChart,previousScene,before.values.length)
  const nextSlots=layoutIndex(nextChart,nextScene,after.values.length)
  if(!priorSlots||!nextSlots)return null
  const interrupted=motion(previousScene)
  const origins=new Float32Array(nextScene.hits.length*2)
  let changed=false
  for(let dot=0;dot<nextScene.hits.length;dot++){
    const key=after.values[nextScene.hits[dot].index]
    const previousDot=priorSlots[priorRows.get(key)]??-1
    for(let axis=0;axis<2;axis++){
      const destination=nextScene.dots[dot*DOT_WORDS+axis]
      let origin=destination
      if(previousDot>=0){
        origin=previousScene.dots[previousDot*DOT_WORDS+axis]
        if(interrupted)origin=interpolate(interrupted.origins[previousDot*2+axis],origin,interrupted.progress)
      }
      origins[dot*2+axis]=origin
      changed||=origin!==destination
    }
  }
  if(!changed)return null
  indices.set(nextScene,{slots:nextSlots,hits:nextScene.hits,dots:nextScene.dots})
  return origins
}

/** Position of a hit in the same materialized scene passed to dotOrigins. */
export function movingDot(scene,hit){
  const layout=scene&&indices.get(scene)
  if(!layout||layout.hits!==scene.hits||layout.dots!==scene.dots||hit?.series!==0)return hit?.pos
  const state=motion(scene)
  const dot=layout.slots[hit.index]
  if(!state||!Number.isInteger(dot)||dot<0)return hit.pos
  const offset=dot*DOT_WORDS
  const x=layout.dots[offset],y=layout.dots[offset+1],z=layout.dots[offset+2]
  if(x!==Math.fround(hit.pos?.[0])||y!==Math.fround(hit.pos?.[1])||z!==Math.fround(hit.pos?.[2]))return hit.pos
  return [
    interpolate(state.origins[dot*2],x,state.progress),
    interpolate(state.origins[dot*2+1],y,state.progress),
    z,
  ]
}
