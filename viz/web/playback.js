const playbackError=message=>Object.assign(new Error(message),{code:"E_TIMELINE_PLAYBACK"})

function playbackTracks(views){
  if(!Array.isArray(views)||!views.length||new Set(views).size!==views.length)
    throw playbackError("Playback needs one or more distinct checked views.")
  const tracks=[]
  for(const view of views){
    const model=view?.model
    const {column,period_ms:period}=model?.interaction?.timeline??{}
    const times=model?.frame_times,points=model?.series?.[0]?.points
    const axis=model?.axes?.[0]
    if(typeof view?.selectMark!=="function"||typeof view.clearSelection!=="function"||
      model?.interaction?.select!==true||typeof column!=="string"||!column.trim()||
      !Number.isInteger(period)||period<16||period>60_000||typeof axis!=="string"||!axis.trim()||
      !Array.isArray(times)||times.length<1||times.length>50_000||
      !Array.isArray(points)||points.length!==times.length)
      throw playbackError("Each view needs a checked selectable timeline and aligned observations.")
    const first=tracks[0]
    if(first&&(first.column!==column||first.period!==period||first.axis!==axis||
      first.times.length!==times.length))
      throw playbackError("Timeline columns, periods, time axes and observations must agree across views.")
    const gaps=new Uint8Array(times.length)
    for(let i=0;i<times.length;i++){
      const time=times[i],point=points[i]
      if(!Number.isFinite(time)||(i>0&&time<=times[i-1])||
        (first&&time!==first.times[i]))
        throw playbackError("Observation times must be finite, strictly increasing and identical across views.")
      if(point===null)gaps[i]=1
      else if(!Array.isArray(point)||point.length!==3||
        !Number.isFinite(point[0])||!Number.isFinite(point[1])||!Number.isFinite(point[2]))
        throw playbackError("Timeline observations must be finite points or explicit gaps.")
    }
    tracks.push({view,model,column,period,axis,times,points,gaps})
  }
  return tracks
}

// Timers pace the checked timeline. A late callback advances directly to the
// frame due at the monotonic deadline, without replaying undisplayed ticks.
export function createPlayback(runtime,views,{
  onFrame=()=>{},onState=()=>{},onError=()=>{},now=()=>performance.now(),
  setTimer=(callback,delay)=>setTimeout(callback,delay),clearTimer=id=>clearTimeout(id),
}={}){
  if(typeof runtime?.timelineFrame!=="function")
    throw playbackError("The checked timeline frame function is unavailable.")
  const tracks=playbackTracks(views)
  const times=tracks[0].times.slice()
  const periodMs=tracks[0].period
  const frameCount=times.length,last=frameCount-1,durationMs=last*periodMs
  let index=0,committed=false,playing=false,applying=false,closed=false,failed=false
  let timer=null,epoch=0,direction,startIndex,startTime,clock

  const sameTrack=track=>{
    const {model,view}=track,timeline=model.interaction?.timeline
    return view.model===model&&model.interaction.select===true&&timeline?.column===track.column&&
      timeline.period_ms===periodMs&&model.axes?.[0]===track.axis&&
      model.frame_times===track.times&&track.times.length===frameCount&&
      model.series?.[0]?.points===track.points&&track.points.length===frameCount
  }

  function checkModel(frame){
    if(tracks.some(track=>!sameTrack(track)||track.times[frame]!==times[frame]||
      (track.points[frame]===null)!==!!track.gaps[frame]))
      throw playbackError("A checked timeline view changed. Open playback again for the current charts.")
  }

  function cancelTimer(){
    epoch++
    if(timer!==null){
      clearTimer(timer)
      timer=null
    }
  }

  function stop(){
    cancelTimer()
    if(playing){
      playing=false
      if(!closed)onState(false)
    }
  }

  function fail(error){
    failed=true
    stop()
    if(!closed)onError(error)
    return false
  }

  // Selection listeners can use .applying to ignore the controller's own
  // changes. Reentrant seeks/plays are ignored while notifying a frame.
  function transact(action){
    if(closed||failed||applying)return false
    applying=true
    try{return action()}
    catch(error){return fail(error)}
    finally{applying=false}
  }

  function commit(frame){
    checkModel(frame)
    const missing=tracks.map(track=>!!track.gaps[frame])
    const already=tracks.map(({view},i)=>{
      if(!committed||frame!==index)return false
      if(!("selectedMark" in view))return true
      const mark=view.selectedMark
      return missing[i]?mark==null:mark?.index===frame&&mark.series===0
    })
    if(already.every(Boolean))return true
    try{
      for(let i=0;i<tracks.length;i++){
        if(closed)return false
        if(already[i])continue
        const track=tracks[i],{view}=track
        if(!sameTrack(track)||track.times[frame]!==times[frame]||
          (track.points[frame]===null)!==missing[i])
          throw playbackError("A checked timeline view changed during selection.")
        if(missing[i])view.clearSelection()
        else if(!view.selectMark(frame,0))
          throw playbackError("A checked observation could not be selected.")
      }
      checkModel(frame)
    }catch(error){
      // A failed commit publishes no frame. Clear pins only on still-current
      // views, leaving any newly installed chart and its selection untouched.
      for(const track of tracks){
        if(sameTrack(track)){
          try{track.view.clearSelection()}catch{}
        }
      }
      throw error
    }
    if(closed)return false
    index=frame
    committed=true
    onFrame({index,time:times[index],missing,elapsedMs:index*periodMs})
    return !closed
  }

  function elapsedFrame(milliseconds,limit){
    // Browser clocks can return fractional milliseconds. Periods and
    // frame boundaries are whole milliseconds in the checked i64 kernel.
    const frame=runtime.timelineFrame(Math.floor(milliseconds),periodMs,limit)
    if(!Number.isInteger(frame)||frame<0||frame>limit)
      throw playbackError("The checked timeline returned an invalid frame.")
    return frame
  }

  function monotonicTime(){
    const value=now()
    if(!Number.isFinite(value))throw playbackError("The playback clock must be finite.")
    clock=clock===undefined?value:Math.max(clock,value)
    return clock
  }

  function schedule(limit,token){
    if(!playing||closed||token!==epoch)return
    const step=Math.abs(index-startIndex)
    const delay=Math.max(1,(step+1)*periodMs-(monotonicTime()-startTime))
    const id=setTimer(()=>{
      if(!playing||closed||token!==epoch||timer!==id)return
      timer=null
      transact(()=>{
        const elapsed=Math.min(limit*periodMs,monotonicTime()-startTime)
        const next=startIndex+direction*elapsedFrame(elapsed,limit)
        if(!commit(next))return false
        if(Math.abs(next-startIndex)===limit)stop()
        else schedule(limit,token)
        return true
      })
    },delay)
    timer=id
  }

  function seek(frame){
    if(closed||failed||applying)return false
    if(!Number.isInteger(frame)||frame<0||frame>last)
      throw playbackError("Choose a valid original observation index.")
    return transact(()=>{
      stop()
      return !closed&&commit(frame)
    })
  }

  function seekMs(milliseconds){
    if(closed||failed||applying)return false
    if(!Number.isFinite(milliseconds)||milliseconds<0||milliseconds>3e9)
      throw playbackError("Choose playback time between 0 and 3,000,000,000 milliseconds.")
    return transact(()=>{
      stop()
      return !closed&&commit(elapsedFrame(milliseconds,last))
    })
  }

  function play(nextDirection=1){
    if(closed||failed||applying)return false
    if(nextDirection!==1&&nextDirection!==-1)
      throw playbackError("Playback direction must be 1 or -1.")
    return transact(()=>{
      if(!commit(index))return false
      if(playing&&direction===nextDirection)return true
      const limit=nextDirection===1?last-index:index
      if(!limit||closed){
        stop()
        return false
      }
      cancelTimer()
      direction=nextDirection
      startIndex=index
      startTime=monotonicTime()
      const token=epoch
      if(!playing){
        playing=true
        onState(true)
      }
      schedule(limit,token)
      return playing
    })
  }

  return Object.freeze({
    seek,seekMs,play,
    pause(){
      if(!playing||closed)return false
      stop()
      return true
    },
    destroy(){
      if(closed)return
      closed=true
      stop()
    },
    get playing(){return playing},
    get applying(){return applying},
    get index(){return index},
    periodMs,durationMs,frameCount,
  })
}
