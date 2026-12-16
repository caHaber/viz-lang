// Checked reference-chart interaction. Projection and all geometry stay in
// view.js. A transition schedules annotation paints only.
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

export function createMarkInteraction({runtime,pen,colors,paint,onSelect,announce,onError,
  motion=globalThis.matchMedia?.("(prefers-reduced-motion: reduce)")}){
  let chart,scene,checked,pinned,position,transition,frame,gesture,closed=false
  let width=0,height=0,points,displayLabel
  const label=()=>checked?.callouts?.find(c=>c.anchor?.kind==="selection")?.label
  const snapshot=()=>pinned?{series:pinned.series,index:pinned.index,value:pinned.value.slice()}:null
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
    if(closed||!event.matches||!transition)return
    stop()
    paint()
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
  function selectMark(index,series=0){
    if(closed||checked?.select!==true||!Number.isSafeInteger(index)||!Number.isSafeInteger(series))return false
    const next=mark(index,series)
    if(!next?.value?.length||!next.value.every(Number.isFinite)||
      !Number.isFinite(next.pos?.[0])||!Number.isFinite(next.pos?.[1]))return false
    if(sameMark(pinned,next))return true
    const from=position
    pinned=next
    stop()
    const {duration_ms:duration,easing}=checked.animation??{}
    if(from&&!motion?.matches&&Number.isInteger(duration)&&duration>=1&&duration<=10000&&
      (easing==="linear"||easing==="smoothstep")&&typeof runtime.selectionEase==="function"){
      transition={start:performance.now(),duration,easing,from,to:position}
      position=from
      frame=requestAnimationFrame(tick)
    }
    paint()
    announce(pinned,label())
    onSelect(snapshot())
    return true
  }
  function clear(){
    gesture=null
    if(!pinned)return false
    pinned=null
    stop()
    paint()
    announce(null)
    onSelect(null)
    return true
  }
  function update(next,built){
    gesture=null
    const previous=pinned
    const keep=chart===next
    chart=next
    scene=built
    points=null
    checked=referenceInteraction(chart,scene)
    pinned=keep&&previous&&checked?.select===true?mark(previous.index,previous.series):null
    if(pinned&&!sameValues(previous.value,pinned.value))pinned=null
    stop()
    return !!previous&&!pinned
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
  function draw(w,h){
    if(!checked)return
    if(w!==width||h!==height){points=null;width=w;height=h;stop()}
    pen.save()
    if(position){
      const [x,y,left,top,size]=position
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
    get enabled(){return checked?.select===true},
    get selected(){return snapshot()},
    get animating(){return !!transition},
    get calloutBounds(){
      const [, ,left,top,size]=transition?.to??position??[]
      return size?[left,top,left+size,top+22]:null
    },
    update,draw,selectMark,clear,
    settle(){
      if(!transition)return
      cancelAnimationFrame(frame)
      position=transition.to
      frame=null;transition=null
    },
    start(event,hit){
      if(checked?.select!==true||!event.isPrimary||event.button!==0||!hit)return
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
      closed=true;pinned=null;gesture=null;points=null;stop()
      scene=chart=checked=null
      motion?.removeEventListener?.("change",reduce)
    },
  }
}
