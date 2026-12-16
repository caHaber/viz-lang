import {movingDot} from "./dot-motion.js"

// Selection motion schedules annotation paints only. During data motion
// the pin shares the GPU's eased progress and the view schedules the paint.
const referenceMarks=new Set(["scatter","line","area","interval","bar"])
const sameMark=(a,b)=>a&&b&&a.series===b.series&&a.index===b.index
const sameValues=(a,b)=>a.length===b.length&&a.every((value,i)=>Object.is(value,b[i]))
const clampCallout=(v,lo,hi)=>Math.min(Math.max(v,lo),Math.max(lo,hi))

function referenceInteraction(chart,scene){
  if(!chart?.interaction||!scene||chart.resident||scene.resident||scene.spatial||
    !referenceMarks.has(chart.kind)||chart.facets?.length||chart.facet_count||chart.uncertainty||chart.has_uncertainty||
    chart.execution?.sampling||chart.execution?.target==="WebGPU compute")return null
  return chart.interaction
}

function canonicalKey(kind,value){
  if(typeof value!=="string")return false
  if(kind==="string")return true
  if(kind!=="i64"||value.length>20||value.trim()!==value||!/^(?:0|-?[1-9][0-9]*)$/.test(value))return false
  const negative=value[0]==="-",digits=negative?value.slice(1):value
  return digits.length<19||digits.length===19&&digits<=(negative?"9223372036854775808":"9223372036854775807")
}

function selectionKeyIndex(chart,key){
  const table=chart.selection_keys
  if(typeof key!=="string"||!key||table?.column!==key||
    !["i64","string"].includes(table?.kind)||!Array.isArray(table.values)||
    !chart.series?.length||chart.series.some(series=>series.points?.length!==table.values.length))return null
  const indices=new Map(),values=[]
  for(const value of table.values){
    if(!canonicalKey(table.kind,value)||indices.has(value))return null
    indices.set(value,values.length)
    values.push(value)
  }
  return {column:key,kind:table.kind,indices,values}
}

export function createMarkInteraction({runtime,pen,colors,paint,onSelect,announce,onError,onReduce,
  motion=globalThis.matchMedia?.("(prefers-reduced-motion: reduce)")}){
  let chart,scene,checked,pinned,position,transition,frame,gesture,closed=false
  let width=0,height=0,points,displayLabel,keys,pinnedKey,pinnedSeries,pinnedKind,revision=0
  const label=()=>checked?.callouts?.find(c=>c.anchor?.kind==="selection")?.label
  const keyAt=index=>keys&&index>=0&&index<keys.values.length?
    {column:keys.column,kind:keys.kind,value:keys.values[index]}:null
  const snapshot=()=>pinned?{series:pinned.series,index:pinned.index,value:pinned.value.slice(),
    ...(pinnedKey?{key:{...pinnedKey}}:{})}:null
  const keySlot=key=>keys&&key?.column===keys.column&&key.kind===keys.kind&&
    typeof key.value==="string"?keys.indices.get(key.value):undefined
  const validHit=hit=>hit?.value?.length&&hit.value.every(Number.isFinite)&&
    Number.isFinite(hit.pos?.[0])&&Number.isFinite(hit.pos?.[1])
  const enabled=()=>checked?.select===true&&(checked.key===undefined||!!keys)
  function notify(){
    announce(pinned??null,pinned?label():undefined)
    onSelect(snapshot())
  }
  const mark=(index,series)=>scene?.hits.find(hit=>hit?.index===index&&hit?.series===series)
  // A bounded screen-space index is built lazily on the first selection of
  // each layout. Never scan a dense scene on a transition frame.
  function coversPoint(l,t,r,b){
    const column=x=>clampCallout(Math.floor(x*128/width),0,127)
    const row=y=>clampCallout(Math.floor(y*128/height),0,127)
    if(!points){
      points=new Uint8Array(128*128)
      for(const hit of scene.hits)points[row(hit.pos[1])*128+column(hit.pos[0])]=1
    }
    const right=column(r+5),bottom=row(b+5)
    for(let y=row(t-5);y<=bottom;y++)
      for(let x=column(l-5);x<=right;x++)if(points[y*128+x])return true
    return false
  }
  function destination(){
    if(!pinned)return
    const [x,y]=pinned.pos,text=label()
    if(!text||!width||!height)return [x,y]
    pen.save()
    pen.font="600 12px system-ui, sans-serif"
    const limit=Math.min(width-20,226)
    displayLabel=text
    if(pen.measureText(text).width>limit){
      const chars=Array.from(text)
      let lo=0,hi=chars.length
      while(lo<hi){
        const n=Math.ceil((lo+hi)/2)
        if(pen.measureText(chars.slice(0,n).join("")+"…").width<=limit)lo=n
        else hi=n-1
      }
      displayLabel=chars.slice(0,lo).join("")+"…"
    }
    const size=Math.ceil(pen.measureText(displayLabel).width)+14
    pen.restore()
    const candidates=[[x+14,y-34],[x-size-14,y-34],[x+14,y+12],[x-size-14,y+12],
      [x-size/2,y-34],[x-size/2,y+12],[x-size/2,y-56],[x-size/2,y+34],
      [x+46,y-34],[x-size-46,y-34],[x+46,y+12],[x-size-46,y+12],
      [x+14,y-62],[x-size-14,y-62],[x+14,y+40],[x-size-14,y+40]]
    let best,lowest=Infinity
    for(const [left,top] of candidates){
      const l=clampCallout(left,3,width-3-size),t=clampCallout(top,3,height-25)
      const r=l+size,b=t+22
      const overlap=(scene.callouts??[]).reduce((total,{bounds:[x0,y0,x1,y1]})=>total+
        Math.max(0,Math.min(r+2,x1)-Math.max(l-2,x0))*Math.max(0,Math.min(b+2,y1)-Math.max(t-2,y0)),0)
      const coversPin=x>=l-10&&x<=r+10&&y>=t-10&&y<=b+10
      const score=overlap+Number(coversPin)*size*22+Number(coversPoint(l,t,r,b))
      if(score<lowest){best=[x,y,l,t,size];lowest=score}
      if(!score)break
    }
    return best
  }
  function stop(){
    if(frame!=null)cancelAnimationFrame(frame)
    frame=null;transition=null
    position=destination()
  }
  function reduce(event){
    if(closed||!event.matches)return
    onReduce?.()
    if(transition){stop();paint()}
  }
  motion?.addEventListener?.("change",reduce)
  function tick(now){
    frame=null
    if(closed||!transition)return
    const {start,duration,from,to,easing}=transition
    const t=Math.max(0,(now-start)/duration)
    if(t>=1){position=to;transition=null;paint();return}
    try{
      const weight=runtime.selectionEase(easing,t)
      if(!Number.isFinite(weight)||weight<0||weight>1)throw Error("Invalid checked selection easing")
      position=from.map((value,i)=>value+(to[i]-value)*weight)
    }catch(error){
      stop()
      paint()
      onError(error)
      return
    }
    paint(false)
    if(!closed&&transition)frame=requestAnimationFrame(tick)
  }
  function animateFrom(from){
    const {duration_ms:duration,easing}=checked.animation??{}
    if(!from||!position||from.length!==position.length||motion?.matches||scene.dotProgress<1||
      !Number.isInteger(duration)||duration<1||duration>10000||
      (easing!=="linear"&&easing!=="smoothstep")||typeof runtime.selectionEase!=="function")return
    transition={start:performance.now(),duration,easing,from,to:position}
    position=from
    frame=requestAnimationFrame(tick)
  }
  function selectMark(index,series=0){
    if(closed||!enabled()||!Number.isSafeInteger(index)||!Number.isSafeInteger(series))return false
    const next=mark(index,series),key=keyAt(index)
    if(!validHit(next)||(keys&&!key))return false
    if(sameMark(pinned,next))return true
    const from=position
    revision++
    pinned=next
    pinnedKey=key
    pinnedSeries=chart.series?.[series]?.name
    pinnedKind=chart.kind
    stop()
    animateFrom(from)
    paint()
    notify()
    return true
  }
  function selectKey(key,series=0){
    const index=keySlot(key)
    return index===undefined?false:selectMark(index,series)
  }
  function clear(){
    gesture=null
    if(!pinned)return false
    revision++
    pinned=pinnedKey=null
    stop()
    paint()
    notify()
    return true
  }
  function update(next,built,resize=false){
    gesture=null
    const token=++revision
    const previous=pinned,previousKey=pinnedKey,from=position
    const keep=chart===next
    const sameDefinition=chart?.execution?.name===next?.execution?.name&&
      chart?.execution?.id===next?.execution?.id
    chart=next
    scene=built
    points=null
    checked=referenceInteraction(chart,scene)
    if(!resize||!keep)keys=checked?.key===undefined?null:selectionKeyIndex(chart,checked.key)
    pinned=pinnedKey=null
    if(previous&&enabled()){
      if(previousKey&&sameDefinition&&pinnedKind===chart.kind&&pinnedSeries===chart.series[previous.series]?.name){
        const index=keySlot(previousKey)
        const hit=index===undefined?null:mark(index,previous.series)
        if(validHit(hit)){pinned=hit;pinnedKey=keyAt(index)}
      }else if(!previousKey&&!keys&&keep){
        const hit=mark(previous.index,previous.series)
        if(hit&&sameValues(previous.value,hit.value))pinned=hit
      }
    }
    stop()
    if(pinnedKey&&!resize&&from&&position&&!sameValues(from,position))animateFrom(from)
    // The renderer flushes a changed selection only after its new scene and
    // base draw are ready. Reapplying the same key/value does not notify again.
    if(previous&&(!pinned||pinnedKey&&(!sameMark(previous,pinned)||!sameValues(previous.value,pinned.value))))
      return ()=>{if(token===revision&&!closed)notify()}
  }
  function textBox(text,point,leader,bounds,strong=false){
    const [l,t,r,b]=bounds
    pen.beginPath()
    pen.moveTo(...point);pen.lineTo(...leader)
    pen.strokeStyle=colors[strong?3:7];pen.lineWidth=1;pen.stroke()
    pen.fillStyle=colors[6];pen.fillRect(l,t,r-l,b-t)
    pen.strokeRect(l+.5,t+.5,r-l-1,b-t-1)
    pen.fillStyle=colors[4]
    pen.font=(strong?"600 ":"")+"12px system-ui, sans-serif"
    pen.textBaseline="middle"
    pen.textAlign="center"
    pen.fillText(text,(l+r)/2,(t+b)/2,Math.max(1,r-l-14))
  }
  function drawPosition(){
    if(!position||!(scene.dotProgress<1))return position
    const [x,y]=movingDot(scene,pinned)
    const [tx,ty,left,top,size]=position
    if(!size)return [x,y]
    const l=clampCallout(left+x-tx,3,width-3-size)
    let t=clampCallout(top+y-ty,3,height-25)
    // A label translated against a viewport edge can cover its own pin.
    if(x>=l-10&&x<=l+size+10&&y>=t-10&&y<=t+32)
      t=y<37?y+12:y-34
    return [x,y,l,t,size]
  }
  function draw(w,h){
    if(!checked)return
    if(w!==width||h!==height){points=null;width=w;height=h;stop()}
    pen.save()
    if(position){
      const [x,y,left,top,size]=drawPosition()
      pen.beginPath();pen.arc(x,y,9,0,Math.PI*2)
      pen.strokeStyle=colors[6];pen.lineWidth=5;pen.stroke()
      pen.strokeStyle=colors[3];pen.lineWidth=2.5;pen.stroke()
      const text=label()
      if(text&&size){
        const leader=[clampCallout(x,left,left+size),clampCallout(y,top,top+22)]
        textBox(displayLabel,[x,y],leader,[left,top,left+size,top+22],true)
      }
    }
    for(const note of scene.callouts??[])textBox(note.text,note.point,note.leader,note.bounds)
    pen.restore()
  }
  function move(event){
    if(gesture?.id===event.pointerId&&
      Math.hypot(event.clientX-gesture.x,event.clientY-gesture.y)>8)gesture=null
  }
  return {
    get enabled(){return enabled()},
    get selected(){return snapshot()},
    get animating(){return !!transition},
    get calloutBounds(){
      const [, ,left,top,size]=transition?.to??drawPosition()??[]
      return size?[left,top,left+size,top+22]:null
    },
    get calloutAvoidance(){
      const current=drawPosition()
      if(!current)return []
      const [x,y,left,top,size]=current
      const boxes=[[x-11,y-11,x+11,y+11]]
      if(size)boxes.push([left,top,left+size,top+22])
      if(transition){
        const [tx,ty,l,t,w]=transition.to
        boxes.push([tx-11,ty-11,tx+11,ty+11])
        if(w)boxes.push([l,t,l+w,t+22])
      }
      return boxes
    },
    update,draw,selectMark,selectKey,clear,
    settle(){
      if(!transition)return
      cancelAnimationFrame(frame)
      position=transition.to
      frame=null;transition=null
    },
    start(event,hit){
      if(!enabled()||!event.isPrimary||event.button!==0||!hit)return
      gesture={id:event.pointerId,x:event.clientX,y:event.clientY,hit}
    },
    move,
    end(event,hit){
      if(gesture?.id!==event.pointerId)return false
      const start=gesture.hit
      move(event)
      const accepted=!!gesture&&event.type==="pointerup"&&sameMark(start,hit)
      gesture=null
      return accepted&&selectMark(hit.index,hit.series)
    },
    leave(event){if(gesture?.id===event.pointerId)gesture=null},
    destroy(){
      closed=true;pinned=pinnedKey=keys=null;gesture=null;points=null;stop()
      scene=chart=checked=null
      motion?.removeEventListener?.("change",reduce)
    },
  }
}

// Guide geometry is already clipped and projected by the checked layout.
// Chips may move around their geometry to keep annotations readable.
export function drawGuideLabels(pen,guides,colors,width,height,occupied){
  const placed=[]
  const padding=7,margin=4,chipHeight=20
  if(width<=2*(padding+margin)||height<chipHeight+2*margin)return placed
  pen.save()
  pen.font="600 11px system-ui, sans-serif"
  pen.textAlign="left"
  pen.textBaseline="middle"
  for(const guide of guides){
    if(!guide.bounds||!guide.label)continue
    const [left,top,right,bottom]=guide.bounds
    const limit=Math.min(194,width-2*(padding+margin))
    let text=guide.label
    if(pen.measureText(text).width>limit){
      const letters=Array.from(text)
      let first=0,last=letters.length
      while(first<last){
        const middle=Math.ceil((first+last)/2)
        if(pen.measureText(letters.slice(0,middle).join("")+"…").width<=limit)first=middle
        else last=middle-1
      }
      text=letters.slice(0,first).join("")+"…"
    }
    const chipWidth=Math.ceil(pen.measureText(text).width)+2*padding
    if(chipWidth>width-2*margin)continue
    const centerX=(left+right)/2,centerY=(top+bottom)/2
    const xs=[left+5,right-chipWidth-5,centerX-chipWidth/2]
    const ys=[top+5,bottom-chipHeight-5,centerY-chipHeight/2]
    const candidates=guide.axis==="x"
      ?ys.flatMap(y=>[centerX-chipWidth/2,right+4,left-chipWidth-4].map(x=>[x,y]))
      :xs.flatMap(x=>[top-chipHeight-4,bottom+4,centerY-chipHeight/2].map(y=>[x,y]))
    const bounds=candidates.map(([x,y])=>{
      const l=clampCallout(x,margin,width-chipWidth-margin)
      const t=clampCallout(y,margin,height-chipHeight-margin)
      return [l,t,l+chipWidth,t+chipHeight]
    }).find(([l,t,r,b])=>occupied.every(([x0,y0,x1,y1])=>
      r+3<=x0||l>=x1+3||b+3<=y0||t>=y1+3))
    if(!bounds)continue
    const [l,t,r,b]=bounds
    pen.fillStyle=colors[6]
    pen.fillRect(l,t,r-l,b-t)
    pen.strokeStyle=colors[guide.end==null?7:5]
    pen.lineWidth=1
    pen.strokeRect(l+.5,t+.5,r-l-1,b-t-1)
    pen.fillStyle=colors[4]
    pen.fillText(text,l+padding,(t+b)/2)
    occupied.push(bounds)
    placed.push(bounds)
  }
  pen.restore()
  return placed
}

export function guideTooltipPlacement(candidates,width,height,boxes){
  let best,minimum=Infinity
  for(const [x,y] of candidates){
    let area=0
    for(const [l,t,r,b] of boxes){
      const overlapWidth=Math.max(0,Math.min(x+width,r)-Math.max(x,l))
      const overlapHeight=Math.max(0,Math.min(y+height,b)-Math.max(y,t))
      area+=overlapWidth*overlapHeight
    }
    if(area<minimum){best=[x,y];minimum=area}
    if(area===0)break
  }
  return best
}
