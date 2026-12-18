import {requirementEditor} from "./requirements.js"

// Snapshot assertions belong to the project. Keep both JSON strings intact
// for verification, including the signed integers inside the input.
export function readFixtureReview(compiler,snapshot){
  if(!Object.hasOwn(snapshot,"fixture_review_json"))return null
  const {source,name,checker,data_id,json,fixture_review_json:raw}=snapshot
  const invalid=()=>Object.assign(Error("Invalid visual fixture review. Export a fresh snapshot."),{code:"E_FIXTURE_REVIEW"})
  if(typeof raw!=="string")throw invalid()
  let record
  try{record=JSON.parse(raw)}catch{throw invalid()}
  if(record?.format!=="viz-lang:fixture-review@1"||record.chart!==name||
     record.checker!==checker||record.data_id!==data_id||
     !Array.isArray(record.fixtures)||!Array.isArray(record.unavailable))throw invalid()
  if(typeof json!=="string"){
    // An Arrow snapshot only lists native checks. It cannot supply any
    // passed assertion or replay on the portable JSON path.
    if(record.fixtures.length||!record.unavailable.every(entry=>
      typeof entry?.name==="string"&&entry.reason==="non_json_input"))throw invalid()
    return {record}
  }
  const check=text=>compiler.reviewFixtures(text,name,json,raw)
  const requirements=(fixture,edits)=>{
    const result=compiler.previewRequirements(source,name,json,raw,fixture,edits)
    const base=record.fixtures.find(entry=>entry.name===fixture)
    if(!base||result.base_rule!==base.rule_id||result.definition!==snapshot.id)throw invalid()
    return result
  }
  return {record,before:check(source),check,requirements}
}

function visualReviewPanel(parent,el,review,compatible,snapshot,download,loadRequirementSnapshot){
  const section=el("details",parent)
  section.id="fixtureReview"
  section.hidden=!review
  if(!review)return
  const {record,before,check}=review
  const summary=el("summary",section)
  const count=record.fixtures.length
  const scope=el("p",section,compatible?
    "Checks use the pinned rows and the CPU reference layout. Run viz preview for all project requirements.":
    "Restore the project base to check a candidate against these rows.")
  scope.className="fixture-scope"
  const rows=record.fixtures.map((fixture,i)=>{
    const row=el("section",section)
    row.dataset.fixture=fixture.name
    el("strong",row,fixture.name)
    const statuses=el("div",row)
    statuses.className="fixture-statuses"
    const beforeCell=el("span",statuses)
    beforeCell.className="fixture-before"
    const afterCell=el("span",statuses)
    afterCell.className="fixture-after"
    const details=el("details",row)
    el("summary",details,"Expected values")
    if(fixture.expected.layout?.camera_hit_extent)
      el("p",details,"Camera bounds use the declared matrix and CPU hit centers, independently of the live camera.")
    if(fixture.expected.provenance)
      el("p",details,"The provenance check matches the pinned data hash and declared dataset name. The origin is the fixture author’s declaration.")
    el("pre",details,JSON.stringify(fixture.expected,null,2))
    if(fixture.native_only.length)el("p",details,"Native only · "+fixture.native_only.join(", "))
    el("p",details,"Rule · "+fixture.rule_id)
    const issue=el("div",row)
    issue.className="fixture-issue"
    const editor=review.requirements?
      requirementEditor(row,el,fixture,review,snapshot,download,loadRequirementSnapshot):null
    return {beforeCell,afterCell,issue,original:before.fixtures[i],editor}
  })
  const reasons={different_dataset:"Different dataset",native_only:"Native checks only",non_json_input:"Arrow input requires native review"}
  for(const entry of record.unavailable){
    const row=el("p",section)
    el("strong",row,entry.name+" · ")
    el("span",row,reasons[entry.reason]||"Unavailable")
  }
  function display(node,phase,result){
    const status=result?.status??"pending"
    node.dataset.status=status
    node.textContent=phase+" · "+status
  }
  function render(after){
    let failure
    for(const [i,{beforeCell,afterCell,issue,original}] of rows.entries()){
      const candidate=after?.fixtures[i]
      display(beforeCell,"Before",original)
      display(afterCell,"After",candidate)
      issue.replaceChildren()
      for(const [label,result] of [["Before",original],["After",candidate]]){
        if(result?.status!=="failed")continue
        const diagnostic=result.diagnostic
        const text=[diagnostic?.code||"E_VISUAL",diagnostic?.message||"Visual check failed"].join(" · ")
        failure??=text
        el("p",issue,label+" · "+text)
        if(diagnostic?.details)el("pre",issue,JSON.stringify(diagnostic.details,null,2))
      }
    }
    summary.textContent="Visual checks · "+(count?count+" fixture"+(count===1?"":"s"):"Native only")+
      (failure?" · Failed":after&&count?" · Passed":"")
    section.classList.toggle("fixture-failed",!!failure)
    if(failure)section.open=true
    return failure
  }
  section.open=count===1
  render()
  return {
    lock(disabled){for(const {editor} of rows)editor?.lock(!compatible||disabled)},
    close(){for(const {editor} of rows)editor?.close()},
    clear(){render()},
    evaluate(source){
      if(!count||!compatible)return
      const failure=render(check(source))
      if(failure)parent.scrollTop=0
      return failure
    }
  }
}

// Send the original pinned JSON to the checked runtime. Comparing JS
// numbers here would collapse wide integers and signed zero.
export function reviewStudioData(compiler,before,after){
  if(typeof before.inputJson!=="string"||typeof after.inputJson!=="string")
    return {unavailable:"Row and category comparison is available for two JSON snapshots. Review other inputs in their original files."}
  const limit=1_048_576
  const tooLarge=json=>json.length>limit||
    (json.length>limit/3&&new TextEncoder().encode(json).length>limit)
  if(tooLarge(before.inputJson)||tooLarge(after.inputJson))
    return {unavailable:"Data exceeds the review limit of 1 MiB per snapshot."}
  const pinned=({inputJson:json,data_id})=>({json,data_id})
  try{return compiler.reviewData(pinned(before),pinned(after))}
  catch{return {unavailable:"The compiler could not verify the pinned JSON data for comparison."}}
}

function dataReviewDetails(record,review){
  if(review.unavailable){
    record("Pinned data comparison",review.unavailable,review.unavailable)
    return
  }
  const show=({count,sample})=>count+(count?" · slots "+sample.join(", ")+(count>sample.length?", …":""):"")
  const {rows,categories}=review
  for(const [label,diff] of [["Pinned rows",rows],["Category slots",categories]]){
    record(label,diff.before,diff.after)
    record(label+" · changed at shared indices",show(diff.changed),show(diff.changed))
    if(diff.removed.count)record(label+" · trailing slots removed",show(diff.removed),show(diff.removed))
    if(diff.added.count)record(label+" · trailing slots added",show(diff.added),show(diff.added))
  }
  if(categories.keysRemoved.count){
    const removed=show(categories.keysRemoved)
    record("Category identities · removed (original slots)",removed,removed)
  }
  if(categories.keysAdded.count){
    const added=show(categories.keysAdded)
    record("Category identities · added (imported slots)",added,added)
  }
  const note="Zero-based input slots. Shifts can change following slots. The comparison uses compiler-canonical input JSON, including exact integers and signed zero. It compares inputs before filtering or layout. Cell values and category labels are hidden."
  record("Comparison basis",note,note)
}

// A v1 Studio packet has no project ID. The caller must ask for explicit
// confirmation before moving the private controls to a compatible snapshot.
export function compareStudioRevision(compiler, base, next, draft, compatible){
  const {snapshot:before,source}=base
  const {snapshot:after,source:nextSource}=next
  const conflicts=[],details=[]
  const show=value=>value==null?"Unavailable":typeof value==="string"?value:JSON.stringify(value)
  const record=(label,oldValue,newValue,conflict)=>{
    const same=JSON.stringify(oldValue)===JSON.stringify(newValue)
    details.push({label,before:show(oldValue),after:show(newValue),same})
    if(!same&&conflict)conflicts.push(conflict)
  }
  record("Revision",before.revision,after.revision)
  record("Chart",before.name,after.name,"The chart names differ.")
  record("Checker",before.checker,after.checker,"The compiler changed.")
  record("Data",before.data_id,after.data_id,"The pinned dataset changed.")
  if(before.data_id===after.data_id&&before.inputJson!==after.inputJson)
    conflicts.push("The imported input does not match its unchanged data fingerprint.")
  if(before.data_id!==after.data_id&&before.name===after.name&&before.checker===after.checker)
    dataReviewDetails(record,reviewStudioData(compiler,before,after))
  record("Requirements",before.rules,after.rules,"The chart’s requirements changed.")
  record("Chart definition",before.id,after.id)
  const callers=snapshot=>Object.entries(snapshot.outside).sort(([a],[b])=>a.localeCompare(b))
  record("Outside callers",callers(before),callers(after),"Outside project callers changed.")
  if(!before.callerMetadata||!after.callerMetadata)
    conflicts.push("Both snapshots must record outside project callers.")
  if(after.revision<=before.revision)conflicts.push("The imported revision must be newer.")
  if(!compatible)conflicts.push("Restore the original project source and input before carrying edits.")
  if(!draft?.edits.length)conflicts.push("There are no private field edits to carry.")
  const oldChartFields=compiler.fields(source,before.name)
  const newChartFields=compiler.fields(nextSource,after.name)
  const oldTitle=oldChartFields.find(field=>field.id==="presentation/title")
  const newTitle=newChartFields.find(field=>field.id==="presentation/title")
  record("Chart title",oldTitle?.value,newTitle?.value)
  if(before.id!==after.id){
    // A checked title-only edit on the old closure must reproduce the entire
    // new chart identity. This also detects changed dependencies and guards.
    let titleOnly=false
    if(oldTitle&&newTitle&&oldTitle.hash!==newTitle.hash){
      try{
        titleOnly=compiler.preview(source,before.name,[{
          id:oldTitle.id,hash:oldTitle.hash,value:newTitle.value,
        }]).after===after.id
      }catch{}
    }
    if(!titleOnly)conflicts.push("The chart or its checked dependencies changed beyond a title edit.")
  }
  if(draft?.edits.length){
    const fieldSet=(text,name)=>{
      try{return compiler.fields(text,name)}catch{return []}
    }
    const oldFields=draft.target===before.name?oldChartFields:fieldSet(source,draft.target)
    const newFields=draft.target===after.name?newChartFields:fieldSet(nextSource,draft.target)
    if((before.outside[draft.target]??0)||(after.outside[draft.target]??0))
      conflicts.push("The edited definition has callers outside this chart.")
    for(const edit of draft.edits){
      const oldField=oldFields.find(field=>field.id===edit.id)
      const newField=newFields.find(field=>field.id===edit.id)
      const label=oldField?.label??edit.id
      record(label+" · checked value",oldField?.value,newField?.value)
      details.push({label:label+" · your edit",before:show(edit.value),same:true})
      if(!oldField||oldField.hash!==edit.hash||JSON.stringify(oldField)!==JSON.stringify(newField))
        conflicts.push(label+" changed or is unavailable in the imported snapshot.")
    }
    if(!conflicts.length){
      try{compiler.preview(nextSource,draft.target,draft.edits)}
      catch(e){conflicts.push(e?.message||"The compiler refused these fields on the imported revision.")}
    }
  }
  return {conflicts,details}
}

let fieldErrors=0
export function createFieldEditor(host,{compiler,getDraft,preview,apply,discard,undo,download,loadRequirementSnapshot}){
  let fields=[],controls=new Map(),reasons=new Map(),inspected=null,base=null,staged=false,busy=false,groupsOpen=new Set(["Presentation","Series","Implementation"])
  let visualReview,target="",outside=0,canUndo=false,generation=0
  const el=(tag,parent,text)=>{const n=document.createElement(tag);if(text!=null)n.textContent=text;parent.append(n);return n}
  host.className="field-editor"
  const shell=el("div",host);shell.className="field-shell"
  const top=el("div",shell);top.className="field-top"
  const title=el("div",top);title.className="field-title"
  el("strong",title,"Shape the chart");el("span",title,"Compiler-defined controls")
  const revisionLabel=el("label",top,"Rev");revisionLabel.className="field-revision"
  const revisionInput=el("input",revisionLabel);revisionInput.type="number";revisionInput.min="0";revisionInput.step="1";revisionInput.value="1";revisionInput.setAttribute("aria-label","Base revision")
  const exportButton=el("button",top,"Export patch ↓");exportButton.type="button"
  const groups=el("div",shell);groups.className="field-groups"
  const actions=el("div",shell);actions.className="field-actions"
  // A separate live region keeps the export reason in step with the fields
  // while preview, apply and conflict messages replace the field message.
  const invalidNote=el("div",shell);invalidNote.className="field-invalid";invalidNote.setAttribute("role","status");invalidNote.setAttribute("aria-live","polite")
  const message=el("div",shell);message.className="field-message";message.setAttribute("role","status");message.setAttribute("aria-live","polite")
  const previewInfo=el("div",shell);previewInfo.className="field-preview-info";previewInfo.hidden=true
  const previewButton=el("button",actions,"Preview changes");previewButton.type="button"
  const applyButton=el("button",actions,"Apply changes");applyButton.type="button"
  const discardButton=el("button",actions,"Discard");discardButton.type="button"
  const undoButton=el("button",actions,"Undo");undoButton.type="button"
  const numericText=value=>Object.is(value,-0)?"-0":String(value)
  const fieldJSON=(value,space)=>JSON.stringify(value,(_,v)=>{
    if(!Object.is(v,-0))return v
    if(!JSON.rawJSON)throw Error("This host cannot export an exact negative zero.")
    return JSON.rawJSON("-0.0")
  },space)
  // A brush field moves a checked guide, so it takes the same validation,
  // preview rows and compiler check before a patch export as the guide fields.
  const guideField=id=>id.startsWith("interaction/guide/")||id.startsWith("interaction/brush/")
  // The visible reason a guide or brush number control holds no proposal
  // value, or "" when it holds one. The control's min and max come from the
  // compiler's field descriptor.
  function guideProblem(c){
    const text=c.value
    if(text===""||c.validity.badInput)return "Enter a number."
    const number=Number(text)
    if(c.validity.rangeUnderflow)return "Enter at least "+c.min+"."
    if(c.validity.rangeOverflow)return "Enter at most "+c.max+"."
    if(!Number.isFinite(number))return "Enter a finite number."
    // Reject nonzero coordinates that underflow to zero. A user who
    // enters an exact signed zero keeps that sign in the proposal.
    if(number===0&&/[1-9]/.test(text.split(/[eE]/,1)[0]))return "Rounds to 0 in f64. Enter 0 or a larger magnitude."
    if(!c.validity.valid)return "Enter a valid number."
    return ""
  }
  function val(f){
    const c=controls.get(f.id)
    if(!c)return f.value
    if(c.type==="number"){
      if(c.value===""||guideField(f.id)&&guideProblem(c))return null
      return Number(c.value)
    }
    if(c.tagName==="SELECT"&&c.value===""&&f.nullable)return null
    return c.value
  }
  function proposal(){
    const edits=[]
    for(const f of fields){
      const value=val(f)
      if(!Object.is(value,f.value))edits.push({id:f.id,hash:f.hash,value})
    }
    return edits
  }
  function updateActions(){
    const edits=proposal()
    const changed=edits.length>0
    const invalid=[]
    for(const [id,reason] of reasons){
      const control=controls.get(id),problem=guideProblem(control)
      reason.textContent=problem;reason.hidden=!problem
      if(problem){control.setAttribute("aria-invalid","true");invalid.push(fields.find(f=>f.id===id).label)}
      else control.removeAttribute("aria-invalid")
    }
    const names=new Intl.ListFormat("en",{type:"conjunction"}).format(invalid)
    invalidNote.textContent=invalid.length?"Export patch is disabled until "+names+(invalid.length===1?" is":" are")+" valid.":""
    visualReview?.lock(busy||changed||staged||!!base?.conflict)
    previewButton.disabled=busy||!changed
    applyButton.disabled=busy||!changed||!staged
    discardButton.disabled=busy||!staged
    undoButton.disabled=busy||!canUndo
    exportButton.disabled=busy||!changed||invalid.length>0||!!(base&&(!inspected||base.conflict||outside))
    host.classList.toggle("is-staged",staged)
    groups.inert=busy
  }
  function scopeMessage(){
    return outside?"Local preview only. "+outside+" other project caller"+(outside===1?"":"s")+" need review in viz preview.":""
  }
  function render(keepTarget=true,pending=null){
    const draft=getDraft()
    generation++
    canUndo=draft.canUndo
    base=draft.snapshot
    if(pending&&draft.targets.includes(pending.target))target=pending.target
    else if(!keepTarget||!draft.targets.includes(target))target=draft.name
    outside=base?.outside?.[target]??0
    inspected=null
    revisionInput.readOnly=!!base
    revisionInput.value=base?.revision??1
    fields=compiler.fields(draft.source,target)
    visualReview?.close()
    controls.clear();reasons.clear();groups.replaceChildren()
    if(draft.lesson){
      const lesson=el("section",groups)
      lesson.id="stationFixtureLesson"
      el("strong",lesson,"Review the station fixture")
      el("p",lesson,"Choose an edit, then preview it. Compare the result with the original fixture below.")
      for(const {label,id,value} of draft.lesson){
        const button=el("button",lesson,label)
        button.type="button"
        button.className="secondary"
        button.onclick=()=>{
          if(staged)invalidateStage()
          target=draft.name
          render()
          const control=controls.get(id)
          if(!control)return
          control.value=value
          control.dispatchEvent(new Event("input",{bubbles:true}))
          control.focus()
        }
      }
    }
    visualReview=visualReviewPanel(groups,el,base?.fixtureReview,draft.compatible,base,download,loadRequirementSnapshot)
    if(draft.targets.length>1){
      const row=el("label",groups);row.className="field-row field-definition"
      el("span",row,"Edit definition")
      const select=el("select",row)
      select.setAttribute("aria-label","Edit definition")
      for(const n of draft.targets){
        const op=el("option",select,draft.definitions[n].kind+" "+n)
        op.value=n
      }
      select.value=target
      select.onchange=async()=>{
        const next=select.value,token=generation
        if(staged)await run(()=>discard())
        if(token!==generation)return
        target=next;render()
        groups.querySelector(".field-definition select")?.focus()
      }
      if(target!==draft.name)el("p",groups,target+draft.definitions[target].signature).className="field-signature"
    }
    const names=[...new Set(fields.map(f=>f.group))]
    for(const name of names){const section=el("section",groups);section.className="field-group";const key="field-group-"+names.indexOf(name);const head=el("button",section,name);head.type="button";head.className="field-group-head";head.setAttribute("aria-expanded",String(groupsOpen.has(name)));head.setAttribute("aria-controls",key);el("span",head,"⌄");const body=el("div",section);body.id=key;body.hidden=!groupsOpen.has(name);head.onclick=()=>{groupsOpen.has(name)?groupsOpen.delete(name):groupsOpen.add(name);body.hidden=!body.hidden;head.setAttribute("aria-expanded",String(!body.hidden))}
      for(const f of fields.filter(x=>x.group===name)){const row=el("label",body);row.className="field-row";el("span",row,f.label);let c
        if(f.control==="select"){c=el("select",row);if(f.nullable){const op=el("option",c,"None");op.value=""}for(const choice of f.choices){const op=el("option",c,choice);op.value=choice}c.value=f.value??""}
        else if(f.id==="body"||f.id==="interaction/declaration"){
          row.classList.add("field-body")
          const interaction=f.id==="interaction/declaration"
          c=el("textarea",row);c.value=f.value??"";c.rows=interaction?6:4;c.spellcheck=false;c.autocapitalize="none"
          if(interaction&&!c.value)c.placeholder='interact select;\ncallout "Selected" at selection;\nanimate selection 300 ms smoothstep;'
        }
        else{c=el("input",row);c.type=f.control==="number"?"number":"text";if(f.control==="number"){
          c.step=f.numeric?(f.numeric.step??"any"):"1"
          if(f.numeric){c.min=f.numeric.min;c.max=f.numeric.max}
          c.value=numericText(f.value)
        }else{c.value=f.value??"";if(f.control==="expression")c.classList.add("field-expression")}}
        c.setAttribute("aria-label",f.label);if(f.hint){c.title=f.hint;c.setAttribute("aria-description",f.hint)}c.dataset.field=f.id;controls.set(f.id,c);c.addEventListener("input",invalidateStage);c.addEventListener("change",invalidateStage)
        if(guideField(f.id)&&f.control==="number"){
          const reason=el("span",row);reason.className="field-error";reason.id="field-error-"+(++fieldErrors);reason.hidden=true
          c.setAttribute("aria-errormessage",reason.id);reasons.set(f.id,reason)
        }
      }
    }
    if(pending?.target===target){
      for(const edit of pending.edits){
        const field=fields.find(field=>field.id===edit.id)
        if(field?.hash===edit.hash)controls.get(edit.id).value=numericText(edit.value??"")
      }
    }
    staged=false;previewInfo.hidden=true
    message.classList.remove("error")
    message.textContent=base?.conflict||scopeMessage()||(pending?.transferred?"Private edits carried forward. Preview them against this revision before exporting.":base?.notice)||(!draft.compatible?"Draft differs from the project base. Undo or restore before exporting.":base?"Revision "+base.revision+" · Preview before exporting.":"")
    updateActions()
  }
  function invalidateStage(){
    generation++
    visualReview?.clear()
    inspected=null
    if(staged){staged=false;discard().catch(()=>{});message.textContent="Preview cleared · review the new changes to preview again."}
    else message.textContent=base?.conflict||scopeMessage()
    previewInfo.hidden=true
    message.classList.remove("error");updateActions()
  }
  async function run(fn,proposal){busy=true;updateActions();try{return await fn(proposal)}catch(e){message.textContent=(e?.code?e.code+" · ":"")+(e?.message||String(e));message.classList.add("error");return null}finally{busy=false;updateActions()}}
  function candidate(edits){const d=getDraft();return compiler.preview(d.source,target,edits)}
  previewButton.onclick=async()=>{
    message.classList.remove("error")
    const edits=proposal(),token=generation
    let proposed,failure
    inspected=null
    try{
      proposed=candidate(edits)
      failure=visualReview?.evaluate(proposed.source)
    }catch(e){
      message.textContent=(e?.code?e.code+" · ":"")+(e?.message||String(e))
      message.classList.add("error")
      updateActions()
      return
    }
    const result=await run(()=>preview(proposed))
    if(!result||token!==generation)return
    const draft=getDraft()
    if(base&&!outside&&!failure&&draft.compatible&&proposed.before===draft.definitions[target].id){
      // Guard the whole chart identity, including the edited dependency.
      const after=target===draft.name?proposed.after:compiler.check(proposed.source).definitions[draft.name].id
      inspected={base:base.revision,fields:{[target]:edits},studio:{
        name:base.name,before:base.id,after,checker:base.checker,rules:base.rules,data_id:base.data_id}}
    }
    staged=true
    previewInfo.replaceChildren()
    if(proposed.affected?.length)el("div",previewInfo,"Affected · "+proposed.affected.join(", ")).className="field-affected"
    for(const edit of edits.filter(edit=>guideField(edit.id))){
      const old=fields.find(field=>field.id===edit.id)
      const next=proposed.fields?.find(field=>field.id===edit.id)
      if(!old||!next)continue
      const row=el("div",previewInfo)
      row.className="field-change"
      el("b",row,old.label)
      el("span",row,numericText(old.value)+" → "+numericText(next.value))
    }
    for(const change of proposed.changes||[]){
      const row=el("div",previewInfo)
      row.className="field-change"
      el("b",row,change.label||change.id)
      el("span",row,numericText(change.before??"None")+" → "+numericText(change.after??"None"))
    }
    const timing=execution=>Object.entries(execution?.timing||{}).map(([k,v])=>
      k.replaceAll("_"," ")+" "+(typeof v==="number"?v.toLocaleString():String(v))).join(" · ")||"—"
    const times=el("div",previewInfo)
    times.className="field-timings"
    el("span",times,"Before · "+timing(result.before))
    el("span",times,"After · "+timing(result.after))
    previewInfo.hidden=false
    message.classList.toggle("error",!!failure)
    message.textContent=failure?failure+" · Private draft only. Patch export is disabled.":
      base?.conflict||scopeMessage()||(base&&!inspected?"Preview is local. Restore the project base before exporting.":
        "Preview ready · review the plot, then export, apply or discard.")
    updateActions()
  }
  applyButton.onclick=async()=>{const edits=proposal();let proposed;try{proposed=candidate(edits)}catch(e){message.textContent=(e?.code?e.code+" · ":"")+(e?.message||String(e));message.classList.add("error");return}const result=await run(()=>apply(proposed,edits));if(result){render();message.textContent="Changes applied."}}
  discardButton.onclick=async()=>{const result=await run(()=>discard());if(result){render();message.textContent="Preview discarded."}}
  undoButton.onclick=async()=>{const result=await run(()=>undo());if(result)render()}
  exportButton.onclick=()=>{
    const revision=Number(revisionInput.value),draft=getDraft()
    if(!Number.isSafeInteger(revision)||revision<0){
      message.textContent="Base revision must be a whole number at least 0."
      message.classList.add("error");return
    }
    if(base&&(!inspected||!draft.compatible||base.conflict))return
    try{
      const edits=proposal()
      if(inspected&&fieldJSON(inspected.fields[target])!==fieldJSON(edits))return invalidateStage()
      if(!inspected&&edits.some(edit=>guideField(edit.id)))candidate(edits)
      const packet=inspected??{base:revision,fields:{[target]:edits}}
      const blob=new Blob([fieldJSON(packet,2)+"\n"],{type:"application/json"})
      download(draft.name+"-edit.json",blob)
    }catch(error){
      message.textContent=(error.code?error.code+" · ":"")+error.message
      message.classList.add("error")
    }
  }
  render(false,getDraft().pending)
  return {
    refresh(pending){render(false,pending)},
    capture(){
      const edits=proposal()
      return edits.length?{target,edits}:null
    },
    cancel(){
      visualReview?.close()
      generation++;inspected=null
      if(staged)discard().catch(()=>{})
      staged=false;message.textContent=""
    },
  }
}
