export function createFieldEditor(host,{compiler,getDraft,preview,apply,discard,undo,download}){
  let fields=[],controls=new Map(),staged=false,busy=false,groupsOpen=new Set(["Presentation","Series"])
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
  const message=el("div",shell);message.className="field-message";message.setAttribute("role","status");message.setAttribute("aria-live","polite")
  const previewInfo=el("div",shell);previewInfo.className="field-preview-info";previewInfo.hidden=true
  const previewButton=el("button",actions,"Preview changes");previewButton.type="button"
  const applyButton=el("button",actions,"Apply changes");applyButton.type="button"
  const discardButton=el("button",actions,"Discard");discardButton.type="button"
  const undoButton=el("button",actions,"Undo");undoButton.type="button"
  function val(f){const c=controls.get(f.id);if(!c)return f.value;if(c.type==="number")return Number(c.value);if(c.tagName==="SELECT"&&c.value===""&&(f.id==="summary/group"||f.id==="summary/order"))return null;return c.value}
  function proposal(){return fields.filter(f=>JSON.stringify(val(f))!==JSON.stringify(f.value)).map(f=>({id:f.id,hash:f.hash,value:val(f)}))}
  function updateActions(){const p=proposal();previewButton.disabled=busy||!p.length;applyButton.disabled=busy||!p.length||!staged;discardButton.disabled=busy||!staged;undoButton.disabled=busy||!getDraft().canUndo;exportButton.disabled=!p.length;host.classList.toggle("is-staged",staged)}
  function render(){
    const draft=getDraft();fields=compiler.fields(draft.source,draft.name);controls.clear();groups.replaceChildren()
    const names=[...new Set(fields.map(f=>f.group))]
    for(const name of names){const section=el("section",groups);section.className="field-group";const key="field-group-"+names.indexOf(name);const head=el("button",section,name);head.type="button";head.className="field-group-head";head.setAttribute("aria-expanded",String(groupsOpen.has(name)));head.setAttribute("aria-controls",key);el("span",head,"⌄");const body=el("div",section);body.id=key;body.hidden=!groupsOpen.has(name);head.onclick=()=>{groupsOpen.has(name)?groupsOpen.delete(name):groupsOpen.add(name);body.hidden=!body.hidden;head.setAttribute("aria-expanded",String(!body.hidden))}
      for(const f of fields.filter(x=>x.group===name)){const row=el("label",body);row.className="field-row";el("span",row,f.label);let c
        if(f.control==="select"){c=el("select",row);if(f.value===null||f.id==="summary/group"||f.id==="summary/order"){const op=el("option",c,"None");op.value=""}for(const choice of f.choices){const op=el("option",c,choice);op.value=choice}c.value=f.value??""}
        else{c=el("input",row);c.type=f.control==="number"?"number":"text";if(f.control==="number"){c.step="1";c.value=f.value}else{c.value=f.value??"";if(f.control==="expression")c.classList.add("field-expression")}}
        c.setAttribute("aria-label",f.label);if(f.hint){c.title=f.hint;c.setAttribute("aria-description",f.hint)}c.dataset.field=f.id;controls.set(f.id,c);c.addEventListener("input",invalidateStage);c.addEventListener("change",invalidateStage)
      }
    }
    staged=false;previewInfo.hidden=true;message.textContent="";updateActions()
  }
  function invalidateStage(){
    if(staged){staged=false;discard().catch(()=>{});message.textContent="Preview cleared · review the new changes to preview again."}
    else message.textContent=""
    message.classList.remove("error");updateActions()
  }
  async function run(fn,proposal){busy=true;updateActions();try{return await fn(proposal)}catch(e){message.textContent=(e?.code?e.code+" · ":"")+(e?.message||String(e));message.classList.add("error");return null}finally{busy=false;updateActions()}}
  function candidate(edits){const d=getDraft();return compiler.preview(d.source,d.name,edits)}
  previewButton.onclick=async()=>{message.classList.remove("error");const edits=proposal();let proposed;try{proposed=candidate(edits)}catch(e){message.textContent=(e?.code?e.code+" · ":"")+(e?.message||String(e));message.classList.add("error");return}const result=await run(()=>preview(proposed));if(result){staged=true;previewInfo.replaceChildren();for(const change of proposed.changes||[]){const row=el("div",previewInfo);row.className="field-change";el("b",row,change.label||change.id);el("span",row,String(change.before??"None")+" → "+String(change.after??"None"))}const timing=execution=>{const t=execution?.timing||{};return Object.entries(t).map(([k,v])=>k.replaceAll("_"," ")+" "+(typeof v==="number"?v.toLocaleString():String(v))).join(" · ")||"—"};const times=el("div",previewInfo);times.className="field-timings";el("span",times,"Before · "+timing(result.before));el("span",times,"After · "+timing(result.after));previewInfo.hidden=false;message.textContent="Preview ready · review the plot, then apply or discard.";updateActions()}}
  applyButton.onclick=async()=>{const edits=proposal();let proposed;try{proposed=candidate(edits)}catch(e){message.textContent=(e?.code?e.code+" · ":"")+(e?.message||String(e));message.classList.add("error");return}const result=await run(()=>apply(proposed,edits));if(result){render();message.textContent="Changes applied."}}
  discardButton.onclick=async()=>{const result=await run(()=>discard());if(result){render();message.textContent="Preview discarded."}}
  undoButton.onclick=async()=>{const result=await run(()=>undo());if(result)render()}
  exportButton.onclick=()=>{const p=proposal(),base=Number(revisionInput.value);if(!Number.isInteger(base)||base<0){message.textContent="Base revision must be a whole number at least 0.";message.classList.add("error");revisionInput.focus();return}const blob=new Blob([JSON.stringify({base,fields:{[getDraft().name]:p}},null,2)+"\n"],{type:"application/json"});download(getDraft().name+"-edit.json",blob)}
  render()
  return {refresh(){render()},cancel(){if(staged)discard().catch(()=>{});staged=false;message.textContent=""}}
}
