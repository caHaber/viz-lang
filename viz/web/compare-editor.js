// The native packet is a draft input, never authority to publish. Evaluate
// the raw fixture in Wasm so JS cannot rewrite numeric or signed-zero keys.
export function checkedPair(runtime,input,example=false){
  const {source,name,fixture_json,revision,chart_requirements:requirements}=input
  if(typeof name!=="string"||typeof source!=="string"||typeof fixture_json!=="string"||
      !example&&(input.format!=="viz-project-comparison-1"||!Number.isSafeInteger(revision)||revision<1))
    throw Error("Choose a complete comparison from viz compare-db.")
  const {evidence,comparison,checker,datasets}=runtime.evaluatePair(source,name,fixture_json)
  const fields=Object.fromEntries(evidence.charts.map(chart=>[chart,runtime.compiler.fields(source,chart)]))
  if(!example){
    if(requirements!==undefined&&(!Array.isArray(requirements)||requirements.length!==2||
      !requirements.every(value=>typeof value==="string"&&/^[a-f0-9]{64}$/.test(value))))
      throw Error("Expected two ordered chart requirements fingerprints.")
    if(checker!==input.checker)throw Error("Compiler changed. Rebuild Studio and export a fresh comparison.")
    const same=(a,b)=>{
      if(a===b)return true
      if(!a||!b||typeof a!=="object"||typeof b!=="object"||Array.isArray(a)!==Array.isArray(b))return false
      const keys=Object.keys(a)
      return keys.length===Object.keys(b).length&&keys.every(k=>Object.hasOwn(b,k)&&same(a[k],b[k]))
    }
    // A native cache hit and a fresh local evaluation can establish the same key.
    if(!same({...input.evidence,reused:false},{...evidence,reused:false})||!same(fields,input.fields))
      throw Error("The checked charts, fields or data differ from the exported comparison. Open a fresh packet.")
  }
  return {name,source,fixture_json,revision,checker,evidence,fields,comparison,example,requirements,
    title:example?input.title:name+" · revision "+revision,
    provenance:example?input.provenance:"Local project · "+datasets.join(" and ")+" · Keys and declared units are pinned.",
    spec:{shared:[true,true]}}
}

const comparableField=field=>["Presentation","Data","Series"].includes(field.group)&&
  !["presentation/kind","presentation/axes/2"].includes(field.id)&&
  ["select","text","expression"].includes(field.control)

export function comparePairRevision(base,next,edits){
  const conflicts=[],details=[]
  const display=value=>value==null?"Unavailable":Array.isArray(value)?value.join(" · "):String(value)
  function record(label,before,after,blocks){
    const same=Array.isArray(before)&&Array.isArray(after)?
      before.length===after.length&&before.every((value,i)=>value===after[i]):before===after
    details.push({label,before:display(before),after:display(after),same})
    if(!same&&blocks)conflicts.push(blocks)
  }
  record("Revision",base.revision,next.revision)
  if(next.revision<=base.revision)conflicts.push("The candidate revision must be newer than the open draft.")
  if(!Object.keys(edits).length)conflicts.push("There are no private field edits to carry forward.")
  record("Comparison name",base.name,next.name,"Comparison names differ.")
  record("Checker",base.checker,next.checker,"The checker changed.")
  const before=base.evidence,after=next.evidence
  record("Ordered charts",before.charts,after.charts,"The ordered chart identities differ.")
  record("Pinned fixture",before.fixture,after.fixture,"The pinned comparison fixture changed.")
  record("Units (X and Y)",before.units,after.units,"Unit tokens changed. Studio does not convert units.")
  record("Paired key membership",before.membership,after.membership,"The set of pinned keys changed.")
  record("Paired keys",before.matched,after.matched)
  const a=JSON.parse(base.fixture_json),b=JSON.parse(next.fixture_json)
  if(before.membership!==after.membership){
    const exampleKeys=(keys,other)=>{
      const lookup=new Set(other)
      const difference=keys.filter(key=>!lookup.has(key))
      return difference.length?difference.length+" · "+difference.slice(0,8).map(key=>JSON.stringify(key)).join(", ")+
        (difference.length>8?" …":""):"None"
    }
    details.push({label:"Keys only in each revision",before:exampleKeys(a.keys,b.keys),after:exampleKeys(b.keys,a.keys),same:false})
  }
  for(const [i,side] of ["left","right"].entries()){
    const label=i===0?"Left":"Right"
    record(label+" definition",before.definitions[i],after.definitions[i],
      Object.hasOwn(edits,before.charts[i])?label+" edited definition changed. Open it separately to review those changes.":undefined)
    record(label+" plot title",base.comparison[side].model.title,next.comparison[side].model.title)
    record(label+" dataset",before.datasets[i],after.datasets[i],label+" dataset changed.")
    record(label+" key column",a.spec[side].key,b.spec[side].key,label+" key column changed.")
    record(label+" category column",a.spec[side].group,b.spec[side].group,label+" category column changed.")
    record(label+" requirements",base.requirements?.[i],next.requirements?.[i],label+" chart requirements changed.")
    if(before.charts[i]!==after.charts[i]||before.definitions[i]===after.definitions[i])continue
    const chart=before.charts[i]
    const oldFields=new Map(base.fields[chart].map(field=>[field.id,field]))
    const newFields=new Map(next.fields[chart].map(field=>[field.id,field]))
    for(const id of new Set([...oldFields.keys(),...newFields.keys()])){
      if(edits[chart]?.some(edit=>edit.id===id))continue
      const oldField=oldFields.get(id),newField=newFields.get(id)
      if(oldField?.hash===newField?.hash)continue
      record(chart+" · "+id+" · field hash",oldField?.hash,newField?.hash)
      record(chart+" · "+id+" · checked value",oldField?.value,newField?.value)
    }
  }
  if(!base.requirements||!next.requirements)conflicts.push("Both packets must include native chart requirements fingerprints.")
  for(const [chart,fields] of Object.entries(edits)){
    for(const edit of fields){
      const matches=(next.fields[chart]??[]).filter(field=>field.id===edit.id)
      const field=matches.length===1&&comparableField(matches[0])?matches[0]:undefined
      const previous=base.fields[chart].find(field=>field.id===edit.id)
      record(chart+" · "+edit.id+" · field hash",edit.hash,field?.hash,chart+" · "+edit.id+" is stale or unavailable.")
      record(chart+" · "+edit.id+" · checked value",previous?.value,field?.value)
      details.push({label:chart+" · "+edit.id+" · private proposal",before:display(edit.value),same:true})
    }
  }
  return {conflicts,details}
}

export function createPairEditor({runtime,find,show,download}){
  const host=find("Editor"),form=find("Fields"),preview=find("Preview"),save=find("SavePatch")
  const reset=find("ResetFields"),notice=find("Review"),rebase=find("Peer"),changes=find("Changes")
  const reviewHost=find("RevisionReview"),reviewTitle=find("RevisionTitle"),reviewStatus=find("RevisionStatus")
  const accept=find("AcceptRevision"),separate=find("OpenSeparate"),keep=find("KeepRevision")
  const controls=[],drafts=new Map()
  let current,slot,staged,pendingReview
  function editList(){
    const grouped=new Map()
    for(const {chart,field,input} of controls){
      const value=input.value
      if(value===String(field.value??""))continue
      if(!grouped.has(chart))grouped.set(chart,[])
      grouped.get(chart).push({id:field.id,hash:field.hash,value})
    }
    return Object.fromEntries(grouped)
  }
  function message(text,failed=false){
    notice.textContent=text
    notice.dataset.error=String(failed)
  }
  function update(){
    const count=Object.keys(editList()).length
    preview.disabled=!!pendingReview||!count
    reset.disabled=!!pendingReview||!count&&!staged
    save.disabled=!!pendingReview||!staged
    rebase.disabled=!!pendingReview||count!==1
    if(count!==1)rebase.checked=false
    form.inert=!!pendingReview
  }
  function invalidate(){
    if(!current)return
    if(staged)show(current.comparison)
    staged=null
    changes.replaceChildren()
    update()
    message(preview.disabled?"Both plots show the original checked data.":"Review both plots before saving.")
    const fields=editList()
    if(!Object.keys(fields).length)drafts.delete(slot)
    else drafts.set(slot,{fields,allowPeer:rebase.checked})
  }
  function open(pair,key,inherited){
    dismiss()
    current=pair
    slot=key
    staged=null
    controls.length=0
    form.replaceChildren()
    changes.replaceChildren()
    host.hidden=!pair
    host.open=false
    if(!pair)return
    const {evidence,example}=pair
    const description=example?"Sample project":"Revision "+pair.revision
    find("EditSummary").textContent="Edit both plots · "+description+" · "+evidence.matched+" pinned keys"
    find("PeerLabel").hidden=example
    find("Peer").checked=false
    save.textContent=example?"Save checked .viz":"Save guarded patch"
    find("Protocol").textContent=example?
      "Preview a change to either chart. To work against a project revision, open a JSON packet from viz compare-db.":
      "Both plots must keep their shared axes, units and paired keys. Review the saved patch with viz preview before applying it."
    const saved=drafts.get(slot)
    const draft=inherited??saved?.fields
    rebase.checked=!inherited&&saved?.allowPeer===true
    for(const chart of evidence.charts){
      const panel=document.createElement("fieldset")
      const title=document.createElement("legend")
      title.textContent=chart
      panel.dataset.chart=chart
      panel.append(title)
      for(const field of pair.fields[chart]){
        // Pinned comparisons are planar, reference scatter plots. The checked
        // descriptor is the source of labels, choices, hints, values and hashes.
        if(!comparableField(field))continue
        const label=document.createElement("label")
        label.textContent=field.label
        const select=field.control==="select"
        const input=document.createElement(select?"select":"input")
        if(select)for(const option of field.choices)input.add(new Option(option,option))
        else {input.type="text";input.spellcheck=false}
        input.dataset.field=field.id
        input.value=draft?.[chart]?.find(edit=>edit.id===field.id)?.value??field.value??""
        if(field.hint){input.title=field.hint;input.setAttribute("aria-description",field.hint)}
        input.addEventListener("input",invalidate)
        input.addEventListener("change",invalidate)
        label.append(input)
        panel.append(label)
        controls.push({chart,field,input})
      }
      form.append(panel)
    }
    invalidate()
    if(inherited)message("Revision "+pair.revision+" accepted. Preview both plots against this revision before saving.")
    else if(draft)message("Restored private edits. Preview them again before saving.")
  }
  function dismiss(){
    pendingReview=null
    reviewHost.hidden=true
    find("RevisionDetails").replaceChildren()
    find("RevisionConflicts").replaceChildren()
    update()
  }
  function review(candidate,onSeparate,onAccept){
    const edits=editList()
    const {conflicts,details}=comparePairRevision(current,candidate,edits)
    show(current.comparison)
    staged=null
    changes.replaceChildren()
    pendingReview={edits,onSeparate,onAccept}
    update()
    message("Review the imported revision before previewing or saving.")
    reviewTitle.textContent="Review revision "+current.revision+" → "+candidate.revision
    reviewStatus.textContent=conflicts.length?
      "Private edits cannot transfer. Keep this draft or open the candidate on its own.":
      "Edited fields and pinned inputs match. Confirm this revision is from the project you intend to edit."
    const list=document.createDocumentFragment()
    for(const conflict of conflicts){
      const item=document.createElement("li")
      item.textContent=conflict
      list.append(item)
    }
    find("RevisionConflicts").replaceChildren(list)
    const records=document.createDocumentFragment()
    for(const {label,before,after,same} of details){
      const item=document.createElement("div"),name=document.createElement("dt")
      name.textContent=label
      item.append(name)
      const previous=document.createElement("dd")
      previous.textContent=same?before:"Current · "+before
      item.append(previous)
      if(!same){
        const next=document.createElement("dd")
        next.textContent="Candidate · "+after
        item.append(next)
      }
      records.append(item)
    }
    find("RevisionDetails").replaceChildren(records)
    accept.disabled=!!conflicts.length
    accept.textContent="Use revision "+candidate.revision+" as this draft’s base"
    reviewHost.hidden=false
    host.open=true
    reviewTitle.focus()
  }
  keep.onclick=()=>{
    dismiss()
    message("Kept private edits on revision "+current.revision+". Preview both plots again before saving.")
    find("EditSummary").focus()
  }
  separate.onclick=()=>pendingReview?.onSeparate()
  accept.onclick=()=>{
    if(!pendingReview||accept.disabled)return
    pendingReview.onAccept(pendingReview.edits)
  }
  rebase.onchange=invalidate
  reset.onclick=()=>{
    for(const {input,field} of controls)input.value=field.value??""
    invalidate()
  }
  preview.onclick=()=>{
    if(!current||pendingReview||preview.disabled)return
    const {revision,name,fixture_json,evidence,checker}=current
    const fields=editList()
    try{
      let source=current.source
      for(const [chart,edits] of Object.entries(fields))
        source=runtime.compiler.preview(source,chart,edits).source
      // Evaluate both modified definitions together. A unit or key violation
      // fails before either pane or the export payload can change.
      const next=runtime.evaluatePair(source,name,fixture_json)
      show(next.comparison)
      const comparison={name,checker,fixture:evidence.fixture,datasets:evidence.datasets,
        before:evidence.definitions,after:next.evidence.definitions,allow_peer_rebase:rebase.checked}
      if(current.requirements)comparison.chart_requirements=current.requirements
      staged={source,patch:{base:revision,fields,comparison}}
      changes.replaceChildren()
      for(const {input,field,chart} of controls){
        if(input.value===String(field.value??""))continue
        const row=document.createElement("li")
        row.textContent=chart+" · "+field.label+" · "+(field.value||"Empty")+" → "+(input.value||"Empty")
        changes.append(row)
      }
      message("Preview ready · "+next.evidence.matched+" paired keys · "+evidence.units.join(" / ")+
        (rebase.checked?" · Untouched peer may change after rechecking.":""))
    }catch(error){
      invalidate()
      message((error.code?error.code+" · ":"")+error.message,true)
    }
    update()
  }
  save.onclick=()=>{
    if(!staged||pendingReview)return
    if(current.example)download("stations.viz",new Blob([staged.source],{type:"text/plain"}))
    else download("comparison-patch.json",new Blob([JSON.stringify(staged.patch,null,2)+"\n"],{type:"application/json"}))
  }
  return {open,review,dismiss}
}
