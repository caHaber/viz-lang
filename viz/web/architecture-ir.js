// Only the checked plan supplies steps, dependencies and intermediate values.
// Submitted drafts and actual inputs remain private to this page.
export function numericInspector({by,compiler,render,select,save}){
  const section=by("Numeric"), form=by("NumericForm"), fields=by("Arguments")
  const name=by("NumericName"), source=by("NumericSource"), status=by("NumericStatus")
  const error=by("NumericError"), download=by("NumericDownload")
  const drafts=new Map()
  let active, current
  const format=x=>Object.is(x,-0)?"−0":String(x)
  function feedback(e){
    error.hidden=!e
    error.textContent=e?[e.code,e.message].filter(Boolean).join(" · "):""
  }
  function outcome(ir){
    const {result,failure}=ir.run
    status.textContent=failure?failure.code+" · "+failure.message:"Result  "+format(result)
    status.dataset.failed=String(!!failure)
  }
  function read(){
    const args=[]
    for(const input of fields.querySelectorAll("input")){
      if(!input.value.trim()||!Number.isFinite(Number(input.value)))
        throw Error("Enter a finite number for "+input.name+". The previous result is still shown.")
      args.push(Number(input.value))
    }
    return args
  }
  function evaluate(args){
    const run=compiler.irTrace(current.source,current.name,args)
    current.run=run;current.args=args
    outcome(current);feedback()
    select(run.failure?.details?.slot??current.plan.result)
  }
  function setInputs(ir){
    fields.replaceChildren()
    ir.plan.parameters.forEach((param,i)=>{
      const label=document.createElement("label"),input=document.createElement("input")
      label.textContent=param.name
      input.type="number";input.step="any";input.required=true;input.name=param.name
      input.value=Object.is(ir.args[i],-0)?"-0":String(ir.args[i])
      label.append(input)
      fields.append(label)
    })
    by("NumericTrip").hidden=ir.plan.definition_id!==active.numeric.root
    outcome(ir)
  }
  async function inspect({source:code,name:key,root,args}){
    const target=active
    if(!target)return
    try{
      if(new TextEncoder().encode(code).length>65536)throw Error("Use at most 64 KiB of source.")
      const plan=compiler.ir(code,key)
      if(root&&root!==plan.definition_id)throw Error("The sample and the compiler differ.")
      const data=compiler.irFlow(code,key)
      const inputs=args??plan.parameters.map((p,i)=>current?.plan.parameters[i]?.name===p.name?current.args[i]:1)
      const run=compiler.irTrace(code,key,inputs)
      const ir={plan,data,source:code,name:key,run,args:inputs}
      if(!await render(ir)||active!==target)return
      current=ir
      download.disabled=false
      setInputs(ir)
      feedback()
    }catch(e){if(active===target)feedback(e)}
  }
  async function restore(){
    source.value=active.numeric.source
    name.value=active.numeric.name
    await inspect(active.numeric)
  }
  by("NumericTrip").onclick=()=>{
    if(!current)return
    const args=[3,-3,2]
    evaluate(args);setInputs(current)
  }
  by("NumericGuards").onclick=async()=>{
    // Only fill the form when the visitor explicitly asks for this example.
    source.value="fn scale(x: f64) -> f64 { (x * 2.0) / -1.0 }"
    name.value="scale"
    await inspect({source:source.value,name:name.value,args:[3]})
  }
  by("NumericRestore").onclick=restore
  download.onclick=()=>{
    if(current)save(JSON.stringify(current.plan,null,2)+"\n",current.name+".ir.json","application/json")
  }
  form.onsubmit=event=>{
    event.preventDefault()
    void inspect({source:source.value,name:name.value.trim()})
  }
  fields.oninput=()=>{
    if(current)try{evaluate(read())}catch(e){feedback(e)}
  }
  function enter(example){
    if(active)drafts.set(active.id,{current,code:source.value,key:name.value})
    active=example.numeric?example:null
    section.hidden=!active
    download.disabled=true
    current=null
  }
  async function reopen(){
    const saved=drafts.get(active.id)
    if(!saved?.current)return restore()
    name.value=saved.key;source.value=saved.code
    await inspect(saved.current)
  }
  return {enter,restore,reopen,detach(){
    current=null;fields.replaceChildren();status.textContent="Private diagram"
    download.disabled=true;by("NumericTrip").hidden=true
  }}
}

export function numericDetails(ir,index){
  const {plan,run}=ir,step=plan.steps[index],loc=plan.locations[index]
  const failed=run.failure?.details.slot===index
  const v=step?run.values[index]:run.result
  const value=failed?"Stopped":v==null?"Skipped":Object.is(v,-0)?"−0":String(v)
  const short=failed?"Stopped":v==null?"—":typeof v==="number"&&value.length>9?
    Number(v.toPrecision(4)).toString():value
  const bytes=loc&&new TextEncoder().encode(plan.source.split("\n")[loc.line-1])
  const expr=loc?new TextDecoder().decode(bytes.slice(loc.column-1,loc.column-1+loc.bytes)):""
  const operation=step?.kind??step?.op??"return"
  const policy=plan.finite_guards
  const guard=policy?.operations.find(op=>op.slot===index)
  return {value,short,failed,skipped:!failed&&v==null,expr,guard,policy,
    location:loc?"Slot "+index+" · Line "+loc.line+", column "+loc.column:"Result · f64",
    description:failed?run.failure.message:!step?run.failure?"Execution stopped before returning a value.":"All checks passed.":
      [operation,expr,step.op==="guard"?"bool":"f64"].join(" · ")}
}
