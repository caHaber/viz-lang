import {flightClock,linkedTime} from "./timeline.js"

// Only public fixtures have a known relationship to the Atlas ephemeris.
// Never guess row identity after editing a chart, importing data or filtering.
export function orbitalLinks(){
  const {ascent,end}=flightClock
  const container=document.getElementById("orbitLinks")
  const atlas=document.getElementById("toAtlas")
  const other=document.getElementById("orbitScope")
  const projection=document.getElementById("orbitProjection")
  const base=location.pathname.endsWith(".html")||location.protocol==="file:"?"./viz-lang-Atlas.html":"/atlas"
  let full,active
  function variant(sample,time){
    if(sample?.name!=="altitude"||!sample.project||time==null)return sample
    if(!full){
      const rows=Array.from({length:513},(_,i)=>{
        const minute=i/512*end
        return [minute,minute/ascent]
      })
      full={...sample,rows,info:"The complete 101.4-minute Atlas flight. A fictional nine-minute ascent leads to a circular orbit at 400 km."}
    }
    return full
  }
  function hide(){active=null;container.hidden=true}
  function show(doc,result,view){
    hide()
    const {sample}=doc
    if(!sample.project||!["altitude","lunar_range","orbit_path","orbit_depth"].includes(sample.name)||
       result.source!==sample.source||result.data!==doc.originalData||result.arrow||result.preview||result.hidden.size)return
    const flight=sample.name==="altitude"
    const fraction=linkedTime()
    const limit=flight&&sample!==full?ascent/end:1
    const last=sample.rows.length-1
    const t=fraction??0
    const index=Math.round(Math.min(1,t/limit)*last)
    active={flight,last,limit,view,sample,t,index}
    container.hidden=false
    projection.hidden=flight
    projection.textContent=sample.name==="orbit_depth"?"Inspect orbit path":"Inspect projection loss"
    other.textContent=flight?(sample===full?"Focus on ascent":"Show full flight"):
        sample.name==="lunar_range"?"Inspect orbit path":"Inspect distance"
    updateLink(t)
    if(fraction!=null)view.inspectMark(index)
  }
  function updateLink(time){
    const {flight,sample,index}=active
    const unit=flight?"min":"days"
    const at=flight?time*end:sample.name==="orbit_path"?null:sample.rows[index][0]
    atlas.href=base+"?t="+time+(flight?"#launch":"#orbit")
    atlas.textContent=at==null?"Atlas · "+(time*100).toFixed(2)+"% of orbit ↗":
      "Atlas · "+at.toFixed(2)+" "+unit+" ↗"
  }
  function pick(hit){
    if(!active||!hit||hit.index===active.index)return
    active.index=hit.index
    active.t=active.limit*hit.index/active.last
    updateLink(active.t)
  }
  function target(projected=false){
    if(!active)return
    const {sample,t,flight}=active
    if(!flight&&projected)return [sample.name==="orbit_depth"?"orbit_path":"orbit_depth",t]
    return flight?["altitude",sample===full?undefined:t]:
      [sample.name==="lunar_range"?"orbit_path":"lunar_range",t]
  }
  return {variant,hide,show,pick,target}
}
