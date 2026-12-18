const ARROW_REVIEW_LIMIT=1024*1024

function arrowReviewEncode(bytes){
  const chunks=[]
  for(let offset=0;offset<bytes.length;offset+=8192)
    chunks.push(String.fromCharCode(...bytes.subarray(offset,offset+8192)))
  return btoa(chunks.join(""))
}

async function arrowReviewPacket(file){
  const bytes=new Uint8Array(await file.arrayBuffer())
  if(!bytes.length||bytes.length!==file.size||bytes.length>ARROW_REVIEW_LIMIT)
    throw Error("Each input must be a complete Arrow IPC stream up to 1 MiB.")
  const hash=await crypto.subtle.digest("SHA-256",bytes)
  const data_id=Array.from(new Uint8Array(hash),byte=>byte.toString(16).padStart(2,"0")).join("")
  return {name:file.name,bytes:bytes.length,data_id,ipc:arrowReviewEncode(bytes)}
}

export function createArrowReview(compiler,fixture){
  if(!compiler?.reviewArrow)return
  const by=id=>document.getElementById(id)
  const dialog=by("arrowReview"),opener=by("reviewArrow"),heading=by("arrowReviewTitle")
  const before=by("arrowReviewBefore"),after=by("arrowReviewAfter"),run=by("arrowReviewRun")
  const key=by("arrowReviewKey")
  const sample=by("arrowReviewSample"),status=by("arrowReviewStatus"),result=by("arrowReviewResult")
  let revision=0,busy=false

  function append(parent,tag,text){
    const element=document.createElement(tag)
    element.textContent=text
    parent.append(element)
    return element
  }

  function controls(){
    run.disabled=!before.files.length||!after.files.length
    run.setAttribute("aria-disabled",String(busy||run.disabled))
    sample.setAttribute("aria-disabled",String(busy))
  }

  function clear(){
    revision++
    busy=false
    result.hidden=true
    result.replaceChildren()
    status.textContent=""
    controls()
  }

  function reset(){
    before.value=after.value=key.value=""
    clear()
  }

  function describe(){
    clear()
    status.textContent=before.files.length&&after.files.length?
      "Compare the selected files when ready.":
      "Choose the before and after streams, then compare."
  }

  function show(report,first,second,description){
    result.hidden=false
    append(result,"h3","Comparison result").id="arrowReviewResultTitle"
    if(description)append(result,"p",description)
    const details=append(result,"details","")
    append(details,"summary","Input fingerprints")
    for(const [label,input] of [["Before",first],["After",second]]){
      const line=append(details,"p",label+" · "+input.name+
        (input.bytes==null?"":" · "+input.bytes.toLocaleString("en-US")+" bytes")+" · SHA-256 ")
      append(line,"code",input.data_id)
    }
    if(report.unavailable){
      status.textContent=report.unavailable
      return
    }
    const keyed=Object.hasOwn(report,"key_column")
    status.textContent=report.bytes_equal?"The two streams have identical bytes.":
      report.logical_equal?"Different bytes, same ordered schema and values.":
      keyed&&report.keyed_equal?"Same keys and values, different row order.":
      keyed?"Differences found in the rows matched by key.":
        "Differences found in the aligned rows."
    const counts=append(result,"dl","")
    const count=(label,value)=>{
      append(counts,"dt",label)
      append(counts,"dd",value.toLocaleString("en-US"))
    }
    count("Columns",report.columns)
    count("Before rows",report.rows.before)
    count("After rows",report.rows.after)
    const changes=[
      ["Rows with value changes",report.rows.values],
      ["Rows with missingness changes",report.rows.missingness],
      [keyed?"Keys added":"Rows added at end",report.rows.added],
      [keyed?"Keys removed":"Rows removed at end",report.rows.removed],
      ...(keyed?[["Rows reordered",report.rows.reordered]]:[]),
      ["Cells with value changes",report.cells.values],
      ["Cells with missingness changes",report.cells.missingness],
    ]
    for(const [label,change] of changes)count(label,change.count)
    append(result,"p",keyed?
      "Rows match by exact key in column "+(report.key_column+1)+". Reordering counts rank changes among keys present in both inputs.":
      "Rows align by position. A row can have both a value change and a missingness change in different cells.")
    if(changes.some(([,change])=>change.sample.length)){
      const positions=append(result,"details","")
      append(positions,"summary","Example change positions")
      append(positions,"p",keyed?
        "Zero-based indices. Added keys use after rows and removed keys use before rows. Matched positions are [before row, after row] or [before row, after row, column].":
        "Zero-based indices. Cell positions are [row, column].")
      const list=append(positions,"ul","")
      for(const [label,change] of changes){
        if(change.sample.length)
          append(list,"li",label+" · "+change.sample.map(position=>JSON.stringify(position)).join(", "))
      }
    }
  }

  async function compare(load,description){
    clear()
    const keyName=key.value||undefined
    const request=revision
    busy=true
    controls()
    status.textContent="Checking both streams locally…"
    const current=()=>dialog.open&&revision===request
    try{
      const [first,second]=await load()
      if(!current())return
      const report=await compiler.reviewArrow(
        {ipc:first.ipc,data_id:first.data_id},{ipc:second.ipc,data_id:second.data_id},keyName)
      if(current())show(report,first,second,description)
    }catch(error){
      if(current()){
        result.hidden=true
        result.replaceChildren()
        status.textContent=error.message||"Unable to review these Arrow streams."
      }
    }finally{
      if(current()){
        busy=false
        controls()
      }
    }
  }

  opener.onclick=()=>{
    reset()
    describe()
    dialog.showModal()
    heading.focus()
  }
  by("arrowReviewClose").onclick=()=>dialog.close()
  dialog.onclose=()=>{
    // A queued close event must not clear a freshly reopened review.
    if(dialog.open)return
    reset()
    if(!opener.hidden)opener.focus({preventScroll:true})
  }
  before.onchange=after.onchange=key.oninput=describe
  by("arrowReviewForm").onsubmit=event=>{
    event.preventDefault()
    if(busy||run.disabled)return
    const left=before.files[0],right=after.files[0]
    compare(()=>{
      if([left,right].some(file=>!file.size||file.size>ARROW_REVIEW_LIMIT))
        throw Error("Choose two nonempty Arrow IPC streams up to 1 MiB each.")
      return Promise.all([arrowReviewPacket(left),arrowReviewPacket(right)])
    })
  }
  sample.hidden=!fixture?.before||!fixture?.after
  sample.onclick=()=>{
    if(busy)return
    before.value=after.value=""
    compare(()=>[fixture.before,fixture.after],fixture.description||"Bundled public sample")
  }
}
