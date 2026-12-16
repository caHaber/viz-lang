import {prepareTideInterval,tideRowCount} from "./tide-interval.js"

const tideStudy="tide_watch"
const tideQuery="interval"
const tideBudget=/\bsample minmax\(([1-9][0-9]{0,4})\);/

function normalizeTideBudget(source){
  const match=tideBudget.exec(source)
  if(!match)return null
  return source.slice(0,match.index)+"sample minmax(@budget);"+source.slice(match.index+match[0].length)
}

export function studioTideLinks(onLocation,notice){
  const $=id=>document.getElementById(id)
  const panel=$("tideLinks"),measure=$("tideMeasure"),controls=$("tideInterval")
  const bounds=[$("tideFrom"),$("tideTo")]
  const readouts=[$("tideFromDetails"),$("tideToDetails")]
  const inspect=[$("tideInspectFrom"),$("tideInspectTo")]
  const report=$("tideReport"),limits=$("tideExtrema"),membership=$("tideMembership")
  const feedback=$("tideFeedback"),clear=$("tideClear"),copy=$("tideCopy")
  const address=$("tideAddress")
  const prepared=new WeakMap()
  const canonical=new WeakMap()
  const fmt=new Intl.NumberFormat("en-US",{maximumSignificantDigits:7})
  let active,generation=0

  function publicSource(doc,source,compiler){
    if(source===doc.sample.source)return true
    const original=normalizeTideBudget(doc.sample.source)
    const candidate=normalizeTideBudget(source)
    if(!candidate||!original)return false
    if(candidate===original)return true
    // Field editor edits return canonical checked source. Compare the entire
    // canonical template with the budget literal removed in exactly one place.
    if(!canonical.has(doc.sample)){
      try{
        const checked=compiler.check(doc.sample.source)
        canonical.set(doc.sample,normalizeTideBudget(checked.canonical))
      }catch{return false}
    }
    return candidate===canonical.get(doc.sample)
  }

  function publicData(doc){
    return doc?.sample.name===tideStudy&&doc.typed===doc.sample.typed&&
      !doc.arrow&&doc.data===doc.originalData
  }

  function hide(){
    generation++
    active=null
    panel.hidden=true
    address.hidden=true
    address.value=""
    feedback.textContent=""
  }

  function route(text,replace=false){
    const url=new URL(location.href)
    if(text===null)url.searchParams.delete(tideQuery)
    else url.searchParams.set(tideQuery,text)
    if(url.href!==location.href){
      history[replace?"replaceState":"pushState"](history.state,"",url)
      onLocation()
    }
  }

  function guardDraft(doc,compiler){
    if(doc?.sample.name!==tideStudy)return
    if(publicData(doc)&&publicSource(doc,doc.source,compiler))return
    hide()
    if(new URL(location.href).searchParams.has(tideQuery)){
      route(null,true)
      notice("Tide interval links require the public checked gauge data and recording schedule.")
    }
  }

  function prime(doc,block){
    if(doc.sample.name===tideStudy&&doc.typed===doc.sample.typed&&!prepared.has(doc)){
      prepared.set(doc,prepareTideInterval(block,{publicView:true}).then(
        handle=>({handle}),error=>({error}),
      ))
    }
  }

  function clock(ordinal){
    return [Math.floor(ordinal/3600),Math.floor(ordinal/60)%60,ordinal%60]
      .map(part=>String(part).padStart(2,"0")).join(":")
  }

  function describe(endpoint){
    const selection=endpoint.status==="missing"?"recording gap":
      fmt.format(endpoint.levelMetres)+" m"+(endpoint.display==="retained"?" · retained on plot":endpoint.display==="excluded"?" · omitted by display sampling":"")
    return clock(endpoint.ordinal)+" · row "+fmt.format(endpoint.ordinal)+" · "+selection
  }

  function present(){
    const {span,display}=active
    measure.hidden=!!span
    controls.hidden=!span
    if(!span)return
    const detail=display.summarize(span)
    const caption=[
      fmt.format(detail.observedCount)+" observed samples",
      fmt.format(detail.missingCount)+" missing samples",
      fmt.format(detail.observedDurationSeconds)+" s observed duration",
      fmt.format(detail.elapsedSeconds)+" s elapsed",
    ]
    report.textContent=caption.join(" · ")
    membership.textContent=detail.display
      ?fmt.format(detail.display.retained)+" observed samples retained on plot · "+
        fmt.format(detail.display.excluded)+" omitted by sampling"
      :""
    const {extrema}=detail
    limits.textContent=extrema?
      "Original water level "+fmt.format(extrema.minimum.valueMetres)+" m at row "+fmt.format(extrema.minimum.ordinal)+
      " to "+fmt.format(extrema.maximum.valueMetres)+" m at row "+fmt.format(extrema.maximum.ordinal)+
      ". Original band "+fmt.format(extrema.lowerMinimum.valueMetres)+" m at row "+fmt.format(extrema.lowerMinimum.ordinal)+
      " to "+fmt.format(extrema.upperMaximum.valueMetres)+" m at row "+fmt.format(extrema.upperMaximum.ordinal)+".":
      "No observed water levels in this interval."
    ;[detail.from,detail.to].forEach((value,i)=>{
      bounds[i].value=String(value.ordinal)
      bounds[i].setAttribute("aria-valuetext",describe(value))
      readouts[i].textContent=describe(value)
      inspect[i].hidden=value.display!=="retained"
    })
  }

  async function show(doc,result,view,compiler){
    hide()
    if(!publicData(doc)||!prepared.has(doc)||!publicSource(doc,doc.source,compiler)||!publicSource(doc,result.source,compiler)||
      result.name!==tideStudy||result.preview||result.arrow||result.hidden.size||
      result.data!==doc.originalData)return
    const token=generation
    const {handle,error}=await prepared.get(doc)
    if(token!==generation)return
    if(error){
      route(null,true)
      notice(error.message)
      return
    }
    const queries=new URL(location.href).searchParams.getAll(tideQuery)
    let display
    try{display=handle.display(result.model.execution?.sampling)}
    catch(error){route(null,true);notice(error.message);return}
    let span=null
    try{
      if(queries.length>1)throw Error("Expected one tide interval link.")
      span=display.decode(queries[0])
    }catch(error){
      route(null,true)
      notice(error.message+" Select an interval on the checked tide gauge to start again.")
    }
    active={span,display,view}
    try{present()}
    catch(error){hide();route(null,true);notice(error.message);return}
    panel.hidden=false
  }

  function commit(span){
    if(!active)return
    const text=span?active.display.encode(span):null
    active.span=span
    address.hidden=true
    address.value=""
    feedback.textContent=""
    route(text)
    present()
  }

  measure.onclick=()=>{
    if(!active)return
    commit(active.display.initialSpan())
    $("routeNotice").hidden=true
    bounds[0].focus()
  }
  clear.onclick=()=>{
    commit(null)
    measure.focus()
  }
  bounds.forEach((input,i)=>{
    input.max=String(tideRowCount-1)
    const apply=()=>{
      if(!active?.span)return
      const candidate=active.span.slice()
      candidate[i]=input.valueAsNumber
      try{
        if(!input.validity.valid)throw Error("Choose an original tide row from 0 to 86,399.")
        commit(candidate)
      }catch(error){
        feedback.textContent=error.message
        input.value=String(active.span[i])
      }
    }
    input.onchange=apply
    input.onkeydown=event=>{
      if(event.key!=="Enter"||event.ctrlKey||event.metaKey||event.altKey)return
      event.preventDefault()
      apply()
    }
  })
  inspect.forEach((button,i)=>button.onclick=()=>{
    if(!active?.span)return
    const ordinal=active.span[i]
    const hit=active.display.retainedIndex(ordinal)
    if(hit>=0)active.view.inspectMark(hit)
  })
  copy.onclick=async()=>{
    if(!active?.span)return
    const entry=active,saved=location.href
    try{
      await navigator.clipboard.writeText(saved)
      if(active===entry&&location.href===saved)feedback.textContent="Tide interval link copied."
    }catch{
      if(active!==entry||location.href!==saved)return
      address.value=saved
      address.hidden=false
      address.focus()
      address.select()
    }
  }
  return {prime,show,hide,guardDraft}
}
