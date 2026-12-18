import assert from "node:assert/strict"
import {createPlayback} from "../web/playback.js"

function fakeClock(){
  let time=0,next=0
  const queue=new Map()
  return {
    get time(){return time},
    get pending(){return queue.size},
    callbacks:()=>Array.from(queue.values(),entry=>entry.callback),
    options:{
      now:()=>time,
      setTimer(callback,delay){
        const id=++next
        queue.set(id,{at:time+delay,callback})
        return id
      },
      clearTimer:id=>queue.delete(id),
    },
    jump(value){
      time=value
      for(const [id,{at,callback}] of queue){
        if(at>time)continue
        queue.delete(id)
        callback()
      }
    },
  }
}

function testView(gaps=[],times=[0,0.25,4,10,20],period=1000){
  let selected=null
  const events=[]
  return {
    model:{
      interaction:{select:true,timeline:{column:"elapsed",period_ms:period}},
      axes:["Elapsed (s)","Signal (m)"],
      frame_times:times.slice(),
      series:[{points:times.map((t,i)=>gaps.includes(i)?null:[t,i,0])}],
    },
    get selected(){return selected},
    get selectedMark(){return selected===null?null:{series:0,index:selected}},
    events,
    selectMark(index,series){
      assert.equal(series,0)
      if(!this.model.series[0].points[index])return false
      events.push(selected=index)
      return true
    },
    clearSelection(){events.push(selected=null)},
  }
}

function setup(views,observer={}){
  const clock=fakeClock(),calls=[],frames=[],states=[],errors=[]
  let playback
  const runtime={
    timelineFrame(ms,period,last){
      assert.ok(Number.isSafeInteger(ms)&&ms>=0&&ms<=3e9)
      assert.ok(period>=16&&period<=60_000)
      assert.ok(last>=0&&last<50_000)
      calls.push([ms,period,last])
      return Math.min(Math.floor(ms/period),last)
    },
  }
  playback=createPlayback(runtime,views,{
    ...clock.options,
    onFrame(frame){
      assert.ok(playback.applying)
      assert.deepEqual(views.map(view=>view.selected),frame.missing.map(missing=>missing?null:frame.index))
      frames.push(frame)
      observer.frame?.(frame,playback)
    },
    onState(state){states.push(state);observer.state?.(state,playback)},
    onError(error){errors.push(error)},
  })
  return {clock,playback,calls,frames,states,errors}
}

{
  const left=testView([2]),right=testView([1])
  const {clock,playback,calls,frames,states,errors}=setup([left,right],{
    frame:(_,handle)=>{
      assert.equal(handle.seek(0),false,"onSelect or onFrame cannot recurse into an in-flight commit")
      assert.equal(handle.play(),false)
    },
  })
  assert.deepEqual([playback.index,playback.periodMs,playback.durationMs,playback.frameCount],[0,1000,4000,5])
  assert.equal(playback.play(),true)
  assert.equal(playback.playing,true)
  const firstTimer=clock.callbacks()[0]
  assert.equal(playback.play(),true)
  assert.equal(clock.pending,1)
  clock.jump(999)
  assert.deepEqual(frames.map(f=>f.index),[0])
  clock.jump(1025.75)
  firstTimer()
  assert.equal(clock.pending,1)
  assert.deepEqual(frames.at(-1),{index:1,time:0.25,missing:[false,true],elapsedMs:1000})
  clock.jump(1999)
  assert.equal(playback.index,1)
  clock.jump(2000)
  assert.deepEqual(frames.at(-1),{index:2,time:4,missing:[true,false],elapsedMs:2000})
  clock.jump(4900)
  assert.deepEqual(frames.map(f=>f.index),[0,1,2,4])
  assert.deepEqual(calls,[[1025,1000,4],[2000,1000,4],[4000,1000,4]])
  assert.deepEqual(states,[true,false])
  assert.equal(playback.playing,false)
  assert.equal(playback.play(),false)
  assert.equal(clock.pending,0)
  assert.equal(playback.play(-1),true)
  clock.jump(5899)
  assert.equal(playback.index,4)
  clock.jump(5900)
  assert.equal(playback.index,3)
  clock.jump(10000)
  assert.equal(playback.index,0)
  assert.equal(playback.play(-1),false)
  assert.deepEqual(states,[true,false,true,false])

  assert.equal(playback.seekMs(1999.5),true)
  assert.equal(playback.index,1)
  assert.equal(playback.seekMs(3e9),true)
  assert.equal(playback.index,4)
  const notifications=frames.length
  assert.equal(playback.seekMs(4500),true)
  assert.equal(frames.length,notifications,"same-frame seeks do not republish")
  assert.throws(()=>playback.seek(-1),{code:"E_TIMELINE_PLAYBACK"})
  assert.throws(()=>playback.seekMs(Infinity),{code:"E_TIMELINE_PLAYBACK"})
  assert.throws(()=>playback.play(0),{code:"E_TIMELINE_PLAYBACK"})

  assert.equal(playback.play(-1),true)
  const ignoredTimer=clock.callbacks()[0]
  assert.equal(playback.seek(2),true)
  ignoredTimer()
  assert.equal(playback.index,2)
  assert.equal(playback.playing,false)
  assert.equal(clock.pending,0)
  assert.deepEqual(errors,[])

  playback.play(-1)
  const stale=clock.callbacks()[0]
  const beforeClose=states.slice()
  playback.destroy()
  assert.deepEqual(states,beforeClose,"teardown must not notify a disposed view")
  stale()
  playback.destroy()
  assert.equal(playback.play(),false)
  assert.equal(playback.seek(0),false)
  assert.equal(playback.index,2)
  assert.equal(clock.pending,0)
}

{
  const left=testView(),right=testView([2])
  const {playback,clock,frames,states}=setup([left,right])
  playback.seek(2)
  left.clearSelection()
  playback.seek(2)
  assert.equal(left.selected,2)
  assert.equal(right.selected,null)
  assert.deepEqual(right.events,[null],"restoring one pin does not clear the already-aligned gap")
  playback.seek(2)
  assert.deepEqual(frames.map(frame=>frame.index),[2,2])
  playback.seek(3)
  left.clearSelection()
  right.clearSelection()
  playback.seek(3)
  assert.equal(left.selected,3)
  assert.equal(right.selected,3)
  playback.play()
  const forward=clock.callbacks()[0]
  playback.play(-1)
  assert.deepEqual(states,[true],"changing direction does not toggle the playing state")
  forward()
  assert.equal(clock.pending,1)
  clock.jump(1000)
  assert.equal(playback.index,2)
  playback.destroy()
}

{
  const view=testView()
  const {clock,playback,frames,states}=setup([view],{frame:({index},handle)=>{
    if(index===2)handle.pause()
  }})
  playback.play()
  clock.jump(2100)
  assert.equal(clock.pending,0)
  assert.equal(playback.playing,false)
  assert.deepEqual(frames.map(frame=>frame.index),[0,2])
  assert.deepEqual(states,[true,false])
  clock.jump(1800) // An injected clock correction must never rewind the next leg.
  playback.play()
  clock.jump(3000)
  assert.equal(playback.index,2)
  clock.jump(3100)
  assert.equal(playback.index,3)
  playback.destroy()
}

{
  const left=testView(),right=testView()
  const {clock,playback,frames,states,errors}=setup([left,right])
  playback.play()
  right.model={...right.model}
  clock.jump(1000)
  assert.deepEqual(frames.map(f=>f.index),[0])
  assert.deepEqual(left.events,[0])
  assert.deepEqual(right.events,[0])
  assert.deepEqual(states,[true,false])
  assert.equal(clock.pending,0)
  assert.equal(playback.seek(3),false)
  assert.equal(errors.length,1)
  assert.match(errors[0].message,/view changed/)
}

{
  const left=testView(),right=testView()
  right.selectMark=()=>false
  const {playback,frames,errors}=setup([left,right])
  assert.equal(playback.seek(1),false)
  assert.equal(playback.playing,false)
  assert.deepEqual(left.events,[1,null])
  assert.deepEqual(frames,[])
  assert.equal(errors.length,1)
}

{
  const state=setup([testView([],[-2])])
  assert.equal(state.playback.play(),false)
  assert.equal(state.playback.durationMs,0)
  assert.deepEqual(state.frames,[{index:0,time:-2,missing:[false],elapsedMs:0}])
  assert.deepEqual(state.states,[])
}

const incompatible=[
  view=>{view.model.axes[0]="Other elapsed (s)"},
  view=>{view.model.axes[0]="Elapsed (ms)"},
  view=>{view.model.interaction.timeline.column="other"},
  view=>{view.model.interaction.timeline.period_ms=16},
  view=>{view.model.frame_times[1]=0.5},
  view=>{view.model.frame_times[1]=0},
  view=>{view.model.frame_times[1]=Infinity},
  view=>{view.model.series[0].points.pop()},
  view=>{view.model.series[0].points[1]=[0,,0]},
  view=>{view.model.interaction.select=false},
  view=>{delete view.model.interaction.timeline},
]
for(const alter of incompatible){
  const other=testView()
  alter(other)
  assert.throws(()=>createPlayback({timelineFrame(){}},[testView(),other]),{code:"E_TIMELINE_PLAYBACK"})
}
const duplicate=testView()
assert.throws(()=>createPlayback({timelineFrame(){}},[duplicate,duplicate]),{code:"E_TIMELINE_PLAYBACK"})
assert.throws(()=>createPlayback({},[duplicate]),{code:"E_TIMELINE_PLAYBACK"})
console.log("Checked timeline playback passed fake clock cadence, gaps, alignment and interruption")
