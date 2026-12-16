// Native requirements can include checks outside the portable subset.
// Export the inspected numeric leaves only. The store applies them against
// the pinned, complete rule and evaluates all native requirements.
export function requirementEditor(row,el,fixture,review,snapshot,download){
  const open=el("button",row,"Edit requirement")
  open.type="button"
  open.className="fixture-edit"
  open.setAttribute("aria-haspopup","dialog")
  let dialog
  const number=n=>Object.is(n,-0)?"-0":String(n)
  const displayError=error=>[error?.code,error?.message||String(error)].filter(Boolean).join(" · ")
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
    const save=el("button",actions,"Export requirement ↓")
    save.className="action"
    for(const button of [reset,preview,save])button.type="button"
    let inspected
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
    function clear(){
      inspected=null
      save.disabled=true
      update()
      reset.disabled=!changes.size
      preview.disabled=!changes.size||!reason.value.trim()||[...changes.values()].some(change=>!change.valid)
      outcome.replaceChildren()
      outcome.removeAttribute("data-status")
    }
    body.oninput=clear
    clear()
    reset.onclick=()=>{
      changes.clear()
      showPage(0)
      clear()
    }
    function serialize(){
      const guard={chart:snapshot.name,before:snapshot.id,checker:snapshot.checker,
        rules:snapshot.rules,data_id:snapshot.data_id,fixture:fixture.name,rule_id:fixture.rule_id,edits:collect()}
      const patch={base:snapshot.revision,mode:"requirements",reason:reason.value.trim(),assertion_edits:guard}
      return JSON.stringify(patch,(_,value)=>Object.is(value,-0)?JSON.rawJSON("-0.0"):value,2)+"\n"
    }
    preview.onclick=()=>{
      clear()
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
