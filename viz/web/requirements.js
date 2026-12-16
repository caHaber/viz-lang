// Native requirements can include checks outside the portable subset.
// Export the inspected numeric leaves only. The store applies them against
// the pinned, complete rule and evaluates all native requirements.
const requirementNumber=n=>Object.is(n,-0)?"-0":String(n)
const requirementError=error=>[error?.code,error?.message||String(error)].filter(Boolean).join(" · ")

function requirementPatch(snapshot,fixture,reason,edits){
  return {base:snapshot.revision,mode:"requirements",reason:reason.trim(),assertion_edits:{
    chart:snapshot.name,before:snapshot.id,checker:snapshot.checker,rules:snapshot.rules,
    data_id:snapshot.data_id,fixture:fixture.name,rule_id:fixture.rule_id,edits,
  }}
}

function requirementBytes(patch){
  return JSON.stringify(patch,(_,value)=>Object.is(value,-0)?JSON.rawJSON("-0.0"):value,2)+"\n"
}

function outsideFixtures(before,after,name){
  const entries=record=>new Map([
    ...record.fixtures.map(f=>[f.name,f.rule_id]),
    ...record.unavailable.map(f=>[f.name,f.reason]),
  ].filter(([id])=>id!==name))
  const a=entries(before),b=entries(after)
  return [...new Set([...a.keys(),...b.keys()])].sort().filter(id=>a.get(id)!==b.get(id))
}

// The Wasm checker returns each fixed value as canonical JSON text. Comparing
// the text also distinguishes -0.0 and integers outside JS's exact range.
function fixedDifferences(before,after){
  if(!before||!after)return []
  const old=new Map(Object.entries(before)),current=new Map(Object.entries(after))
  return [...new Set([...old.keys(),...current.keys()])].sort().flatMap(id=>{
    const base=old.get(id),head=current.get(id)
    if(base===head)return []
    const label=base===undefined?"Added check":head===undefined?"Removed check":"Changed check"
    return [{id,base,head,label,fixed:true}]
  })
}

export function transferRequirementDraft({snapshot,fixture,record,edits,reason,next}){
  if(next.revision<=snapshot.revision)throw Error("Select a snapshot from a newer revision.")
  if(snapshot.name!==next.name||snapshot.id!==next.id||snapshot.checker!==next.checker)
    throw Error("The checked chart name, definition, or checker changed.")
  if(snapshot.data_id!==next.data_id)throw Error("The snapshot pins different data.")
  const targetReview=next.fixtureReview
  const fixtures=targetReview?.record.fixtures.filter(item=>item.name===fixture.name)
  if(!targetReview?.requirements||fixtures.length!==1)
    throw Error("The named fixture is unavailable in the newer snapshot.")
  const target=fixtures[0]
  const head=targetReview.requirements(fixture.name,[])
  const old=new Map(record.fields.map(field=>[field.id,field]))
  const current=new Map(head.fields.map(field=>[field.id,field]))
  const draft=new Map(edits.map(edit=>[edit.id,edit]))
  if(!edits.length||!reason.trim()||draft.size!==edits.length||
    edits.some(edit=>old.get(edit.id)?.hash!==edit.hash||!Number.isFinite(edit.value)))
    throw Error("Complete the private numeric draft and give a reason before reviewing.")
  if(old.size!==record.fields.length||current.size!==head.fields.length)
    throw Error("The fixture has ambiguous editable field IDs.")
  const fields=new Set([...old.keys(),...current.keys()])
  const deltas=[...fields].flatMap(id=>{
    const field=old.get(id),newest=current.get(id),privateEdit=draft.get(id)
    const drift=!Object.is(field?.value,newest?.value)
    return drift||privateEdit?[{id,label:field?.label??newest.label,base:field?.value,head:newest?.value,
      proposed:privateEdit?.value,drift,overlap:drift&&!!privateEdit}]:[]
  })
  const outside=outsideFixtures(snapshot.fixtureReview.record,targetReview.record,fixture.name)
  const fixed=fixedDifferences(record.context_values,head.context_values)
  const contextMatches=typeof record.context_id==="string"&&!!record.context_id.trim()&&
    record.context_id===head.context_id&&!fixed.length
  const nativeOnly=[...new Set([...(record.native_only??[]),...(head.native_only??[])])].sort()
  const matches={deltas,fixed,nativeOnly,outside,contextMatches,rulesChanged:snapshot.rules!==next.rules}
  if(fields.size!==old.size||fields.size!==current.size)
    return {...matches,error:"The editable field IDs changed in the newer fixture."}
  if(!contextMatches)return {...matches,error:"The noneditable fixture context differs or is unavailable. Transfer requires matching checked context in both snapshots."}
  if(deltas.some(field=>field.overlap))return {...matches,error:"The newer revision changes a drafted field. Resolve the overlap before transferring."}
  if(record.before.status!=="passed"||head.before.status!=="passed")
    return {...matches,error:"Both original portable fixture checks must pass."}
  const remapped=edits.map(({id,value})=>({id,hash:current.get(id).hash,value}))
  let source
  try{source=snapshot.fixtureReview.requirements(fixture.name,edits)}
  catch(error){return {...matches,error:requirementError(error)}}
  if(source.before.status!=="passed"||source.after?.status!=="passed"){
    const failure=source.after?.diagnostic??source.before?.diagnostic
    return {...matches,error:"The original draft fails portable review."+(failure?" "+requirementError(failure):"")}
  }
  let checked
  try{checked=targetReview.requirements(fixture.name,remapped)}
  catch(error){return {...matches,error:requirementError(error)}}
  if(checked.before.status!=="passed"||checked.after?.status!=="passed"){
    const failure=checked.after?.diagnostic??checked.before?.diagnostic
    return {...matches,error:failure?requirementError(failure):"The merged portable check failed."}
  }
  return {...matches,patch:requirementPatch(next,target,reason,remapped)}
}

export function requirementEditor(row,el,fixture,review,snapshot,download,loadSnapshot){
  const open=el("button",row,"Edit requirement")
  open.type="button"
  open.className="fixture-edit"
  open.setAttribute("aria-haspopup","dialog")
  let dialog
  const number=requirementNumber
  const displayError=requirementError
  function show(){
    if(dialog||open.disabled)return
    dialog=el("dialog",document.body)
    dialog.id="requirementEditor"
    dialog.setAttribute("aria-labelledby","requirementTitle")
    const box=el("div",dialog)
    const head=el("div",box)
    head.className="spread"
    el("span",head,"Requirements · revision "+snapshot.revision).className="eyebrow"
    const close=el("button",head,"Close")
    close.type="button"
    close.onclick=()=>dialog.close()
    dialog.onclose=()=>{dialog.remove();dialog=null}
    el("h2",box,"Edit a visual requirement").id="requirementTitle"
    el("strong",box,fixture.name)
    el("p",box,"The chart and input stay fixed. Review the proposed bounds against the pinned data before exporting a separate requirements patch.")
    const body=el("div",box)
    const outcome=el("section",box)
    outcome.id="requirementOutcome"
    outcome.setAttribute("aria-live","polite")
    outcome.setAttribute("aria-atomic","true")
    const activeDialog=dialog
    dialog.showModal()
    let record
    try{record=review.requirements(fixture.name,[])}
    catch(error){outcome.textContent=displayError(error);return}
    if(!record.fields.length){
      outcome.textContent="This fixture has no editable numeric bounds. Inspect its full rule with viz rules."
      return
    }
    if(record.native_only.length)el("p",body,"Native checks kept in this rule · "+record.native_only.join(", "))
    const why=el("label",body,"Reason for this requirement")
    const reason=el("textarea",why)
    reason.id="requirementReason"
    reason.rows=2
    reason.required=true
    // Named fixtures can carry a point check per observation. Bound the
    // number of live form controls while retaining edits across pages.
    const size=16
    const pages=Math.ceil(record.fields.length/size)
    const changes=new Map()
    let page=0,entries,previous,next,summary
    if(pages>1){
      const pager=el("div",body)
      pager.className="requirement-pager"
      summary=el("span",pager)
      summary.setAttribute("aria-live","polite")
      previous=el("button",pager,"Previous fields")
      next=el("button",pager,"Next fields")
      previous.type=next.type="button"
      previous.onclick=()=>showPage(page-1,true)
      next.onclick=()=>showPage(page+1,true)
    }
    const list=el("div",body)
    list.className="assertion-fields"
    function showPage(index,focus=false){
      page=index
      list.replaceChildren()
      const start=page*size
      entries=record.fields.slice(start,start+size).map((field,offset)=>{
        const label=el("label",list)
        const name=el("span",label,field.label)
        el("small",name,"Current "+number(field.value))
        const input=el("input",label)
        input.dataset.assertion=field.id
        input.type="number";input.step="any";input.required=true
        input.setAttribute("aria-label",field.label)
        if(field.min!=null)input.min=String(field.min)
        if(field.max!=null)input.max=String(field.max)
        input.value=changes.get(field.id)?.text??number(field.value)
        label.classList.toggle("changed",changes.has(field.id))
        return {field,input,label,order:start+offset}
      })
      if(pages>1){
        previous.disabled=page===0
        next.disabled=page+1===pages
        counts()
        if(focus)entries[0].input.focus()
      }
    }
    function counts(){
      if(!summary)return
      const error=[...changes.values()].find(change=>!change.valid)
      summary.textContent="Page "+(page+1)+" of "+pages+" · "+changes.size+" changed"+
        (error?" · Check page "+(error.page+1):"")
    }
    showPage(0)
    const actions=el("div",box)
    actions.className="requirement-actions"
    const reset=el("button",actions,"Reset bounds")
    const preview=el("button",actions,"Review requirement")
    const save=el("button",actions,"Export requirement · r"+snapshot.revision+" ↓")
    save.className="action"
    for(const button of [reset,preview,save])button.type="button"
    let inspected
    const transfer=el("details",box)
    transfer.id="requirementTransfer"
    actions.before(transfer)
    el("summary",transfer,"Review on a newer snapshot")
    el("p",transfer,"Open a private Studio snapshot from this project. The original draft stays open.")
    const pick=el("label",transfer,"Newer Studio snapshot")
    const file=el("input",pick);file.type="file";file.accept=".json,application/json"
    file.id="requirementTransferFile"
    const candidateLabel=el("p",transfer)
    candidateLabel.id="requirementTransferCandidate"
    candidateLabel.setAttribute("role","status")
    const ackLabel=el("label",transfer)
    ackLabel.className="requirement-confirm"
    const ack=el("input",ackLabel);ack.type="checkbox";ack.id="requirementTransferSameProject"
    el("span",ackLabel,"Both snapshots came from the project I intend to edit.")
    const buttons=el("div",transfer)
    buttons.className="requirement-transfer-actions"
    const inspectTransfer=el("button",buttons,"Review transfer")
    inspectTransfer.id="requirementTransferCheck"
    inspectTransfer.type="button"
    const transferOutcome=el("div",transfer)
    transferOutcome.id="requirementTransferOutcome"
    const transferStatus=el("p",transferOutcome)
    transferStatus.setAttribute("role","status")
    const transferDiff=el("div",transferOutcome)
    const exportTransfer=el("button",transfer,"Export transferred requirement ↓")
    exportTransfer.id="requirementTransferSave"
    exportTransfer.className="action"
    exportTransfer.type="button"
    let candidate,approved,importVersion=0
    function showDifferences(deltas){
      if(!deltas.length)return
      const list=el("ul",transferDiff)
      list.className="requirement-transfer-diff"
      const pages=Math.ceil(deltas.length/size)
      let currentPage=0,counter,prev,next
      function draw(){
        list.replaceChildren()
        for(const change of deltas.slice(currentPage*size,(currentPage+1)*size)){
          const item=el("li",list)
          if(change.fixed)item.dataset.contextDiff=change.id
          else item.dataset.assertionDiff=change.id
          el("strong",item,change.label)
          el("code",item,change.id)
          const shown=value=>value===undefined?"Absent":change.fixed?value:number(value)
          el("p",item,"Base "+shown(change.base)+" · Head "+shown(change.head)+
            (change.proposed===undefined?"":" · Draft "+number(change.proposed)))
          if(change.overlap)el("b",item,"Overlap")
          else if(change.drift)el("span",item,"Changed in head")
        }
        if(counter){
          counter.textContent="Differences page "+(currentPage+1)+" of "+pages
          prev.disabled=currentPage===0
          next.disabled=currentPage+1===pages
        }
      }
      if(pages>1){
        const pager=el("div",transferDiff)
        pager.className="requirement-pager"
        list.before(pager)
        counter=el("span",pager)
        counter.setAttribute("role","status")
        prev=el("button",pager,"Previous differences")
        next=el("button",pager,"Next differences")
        prev.type=next.type="button"
        prev.onclick=()=>{currentPage--;draw();if(prev.disabled)next.focus()}
        next.onclick=()=>{currentPage++;draw();if(next.disabled)prev.focus()}
      }
      draw()
    }
    // Empty or invalid fields fail form validation before conversion.
    function collect(){
      return [...changes.values()].sort((a,b)=>a.order-b.order).map(({field,text})=>({id:field.id,hash:field.hash,value:Number(text)}))
    }
    function update(){
      for(const {field,input,label,order} of entries){
        const text=input.value,valid=input.validity.valid
        const changed=!valid||!Object.is(field.value,Number(text))
        label.classList.toggle("changed",changed)
        if(changed)changes.set(field.id,{field,text,valid,page,order})
        else changes.delete(field.id)
      }
      counts()
    }
    function clear(resetTransfer=true){
      inspected=null
      save.disabled=true
      update()
      reset.disabled=!changes.size
      preview.disabled=!changes.size||!reason.value.trim()||[...changes.values()].some(change=>!change.valid)
      outcome.replaceChildren()
      outcome.removeAttribute("data-status")
      if(resetTransfer)invalidateTransfer()
    }
    body.oninput=()=>clear()
    clear()
    reset.onclick=()=>{
      changes.clear()
      showPage(0)
      clear()
    }
    function serialize(){
      return requirementBytes(requirementPatch(snapshot,fixture,reason.value,collect()))
    }
    function invalidateTransfer(){
      approved=null
      ack.disabled=!candidate
      inspectTransfer.disabled=!candidate||!ack.checked||preview.disabled
      exportTransfer.disabled=true
      exportTransfer.hidden=true
      transferOutcome.removeAttribute("data-status")
      transferStatus.textContent=""
      transferDiff.replaceChildren()
    }
    ack.onchange=invalidateTransfer
    file.onchange=async()=>{
      const selected=file.files[0]
      if(!selected)return
      const attempt=++importVersion
      candidate=null
      ack.checked=false
      invalidateTransfer()
      candidateLabel.textContent="Checking the local snapshot…"
      file.value=""
      try{
        const next=await loadSnapshot(selected)
        if(dialog!==activeDialog||!activeDialog.open||attempt!==importVersion)return
        candidate=next
        candidateLabel.textContent=selected.name+" · Checked "+next.name+" · revision "+snapshot.revision+" → "+next.revision
        invalidateTransfer()
      }catch(error){
        if(dialog===activeDialog&&activeDialog.open&&attempt===importVersion)candidateLabel.textContent=displayError(error)
      }
    }
    inspectTransfer.onclick=()=>{
      update()
      invalidateTransfer()
      if(inspectTransfer.disabled)return
      try{
        const result=transferRequirementDraft({snapshot,fixture,record,edits:collect(),reason:reason.value,next:candidate})
        if(result.outside.length)el("p",transferDiff,"Other reported fixture changes · "+result.outside.join(", "))
        else if(result.rulesChanged)el("p",transferDiff,"The full requirements fingerprint changed. This review covers the named fixture.")
        if(!result.contextMatches){
          if(result.nativeOnly.length)el("p",transferDiff,"Only native review has the values for "+result.nativeOnly.join(", ")+".")
          if(!result.fixed.length)el("p",transferDiff,"No portable value explains this guard. Run viz transfer-requirements on the original project to inspect all checks.")
        }
        showDifferences([...result.fixed,...result.deltas])
        if(result.error)throw Error(result.error)
        approved={candidate,original:serialize(),bytes:requirementBytes(result.patch)}
        transferOutcome.dataset.status="passed"
        transferStatus.textContent="Portable checks passed on revision "+candidate.revision+
          ". Export a separate patch and run native review for the full requirements."
        exportTransfer.textContent="Export transferred requirement · r"+candidate.revision+" ↓"
        exportTransfer.hidden=false
        exportTransfer.disabled=false
      }catch(error){
        transferOutcome.dataset.status="failed"
        transferStatus.textContent=displayError(error)
      }
      transferOutcome.scrollIntoView({block:"nearest"})
    }
    exportTransfer.onclick=()=>{
      update()
      if(!approved||approved.candidate!==candidate||!ack.checked||open.disabled||
        [...changes.values()].some(change=>!change.valid)||approved.original!==serialize())return invalidateTransfer()
      download(snapshot.name+"-requirements-r"+candidate.revision+".json",new Blob([approved.bytes],{type:"application/json"}))
    }
    preview.onclick=()=>{
      clear(false)
      if(preview.disabled)return
      try{
        const edits=collect()
        const {before,after}=review.requirements(fixture.name,edits)
        outcome.dataset.status=after.status
        el("strong",outcome,"Portable checks · before "+before.status+" · after "+after.status)
        const diff=el("ul",outcome)
        for(const {id,value} of edits){
          const {field}=changes.get(id)
          el("li",diff,field.label+" · "+number(field.value)+" → "+number(value))
        }
        const failure=after.diagnostic??before.diagnostic
        if(failure){
          el("p",outcome,displayError(failure))
          if(failure.details)el("pre",outcome,JSON.stringify(failure.details,null,2))
        }else if(before.status==="passed"&&after.status==="passed"){
          inspected=serialize()
          save.disabled=false
          el("p",outcome,"Review the complete rule with viz review-requirements, then run viz preview before publishing.")
        }
      }catch(error){
        outcome.dataset.status="failed"
        outcome.textContent=displayError(error)
      }
      outcome.scrollIntoView({block:"nearest"})
    }
    save.onclick=()=>{
      update()
      if(!inspected||open.disabled||[...changes.values()].some(change=>!change.valid)||inspected!==serialize())return clear()
      download(snapshot.name+"-requirements.json",new Blob([inspected],{type:"application/json"}))
    }
  }
  open.onclick=show
  return {
    lock(disabled){
      open.disabled=disabled
      open.title=disabled?"Restore the project base and clear chart edits before changing a requirement.":""
      if(disabled)dialog?.close()
    },
    close(){dialog?.close()},
  }
}
