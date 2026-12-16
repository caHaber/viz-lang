// These fixtures are checked as written. Descriptor flags come from the
// compiler's facts and graph, and the policy results come from .viz.
const policyName="gpu_lowering"
const policySymbol="std::compiler::gpu_lowering"
const policyImport="use "+policySymbol+";"
const routes=[
  "Unsupported body","Interactive reference","Reference f64 precision",
  "Integer map","Float map","Integer project","Float project","Float reduce",
]
const expectedPlans=[null,null,null,["map","i32"],["map","f32"],["project","i32"],["project","f32"],["reduce","f32"]]
const presets={
  plain:"fn plain(x: f64) -> f64 { x }",
  interaction:`chart interaction(x: i64, y: i64) {
    missing reject;
    interact select;
    scatter(to_float(x), to_float(y));
}`,
  reference:"chart reference(x: f64, y: f64) { missing reject; line(x, y); }",
  integers:"kernel integers(x: i64) -> i64 { x }",
  floats:"kernel floats(x: f64) -> f64 { x }",
  exact:"chart exact(x: i64, y: i64) { missing reject; scatter(to_float(x), to_float(y)); }",
  approx:"chart approx(x: f64, y: f64) { compute gpu; missing reject; scatter(x, y); }",
  reduced:`chart reduced(group: String, x: f64) {
    compute gpu;
    missing reject;
    data rows |> group_by(group) |> summarize(minimum = min(x));
    scatter(group_index, minimum);
}`,
  mixed:"chart mixed(x: i64, y: f64) { compute gpu; missing reject; scatter(to_float(x), y); }",
}

function descriptor(definition,nodes){
  const body={fn:0,kernel:1,chart:2}[definition.kind]
  if(body===undefined)throw Error("The checked example has an unknown definition kind.")
  const names=Object.keys(nodes)
  return [body,names.some(id=>id.startsWith("interaction/")),names.some(id=>id.startsWith("summary/reducers/")),
    nodes["backend/compute"]?.metadata==="gpu",definition.parameters.every(param=>param.ty==="I64")]
}

function verifyDevice(compiler,source,name,graph,body,route,policyId){
  const device=graph.dependency_groups?.eligible_device
  if(!device)throw Error("The checked graph did not report device eligibility.")
  const policy=device.definitions[policySymbol]
  if(body===0?policy!==undefined:policy!==policyId)
    throw Error("The compiler graph and selected routing policy have different identities.")
  const plan=graph.nodes["backend/kernel"]?.metadata
  if(device.eligible){
    const expected=expectedPlans[route]
    if(!expected||!plan||expected[0]!==plan.stage||expected[1]!==plan.precision||plan.lowering_policy_id!==policyId)
      throw Error("The checked stage differs from the descriptor route.")
    const artifact=compiler.compile(source,name,"webgpu")
    if(artifact.id!==graph.root||artifact.abi.stage!==plan.stage||artifact.abi.precision!==plan.precision)
      throw Error("The emitted kernel differs from the checked stage.")
    return {
      stage:plan.stage+" · "+plan.precision+" · eligible",
      proof:artifact.dispatch_eligible?"The artifact passes its compile-time dispatch gate.":
        "Dispatch requires proof for "+artifact.proof_required.join(", ")+".",
    }
  }
  let rejection
  try{compiler.compile(source,name,"webgpu")}
  catch(error){rejection=error}
  if(!rejection||!device.diagnostic_code||plan||rejection.code!==device.diagnostic_code)
    throw Error("The graph and compiler did not agree on device rejection.")
  return {stage:device.diagnostic_code+" · "+rejection.message,proof:""}
}

export function policyInspector({by,compiler,save}){
  const panel=by("Policy"), select=by("PolicyPreset"), result=by("PolicyResult")
  const error=by("PolicyError"), inputs=by("PolicyInputs")
  const labels=["body","interaction","summary","explicit","all_i64"]
  const bodies=["other","kernel","chart"]
  let enabled=false,policy,selected

  function evaluate(){
    if(!enabled||!panel.open)return
    const name=select.value
    if(name===selected)return
    result.hidden=true
    error.hidden=true
    try{
      if(!policy){
        const closure=compiler.closure(policyImport,policyName)
        const emitted=compiler.compile(closure.source,policyName,"wasm")
        if(closure.id!==emitted.id)throw Error("The emitted Wasm and checked policy have different identities.")
        const invoke=new WebAssembly.Instance(emitted.module).exports[policyName]
        policy={...closure,invoke}
      }
      const source=presets[name]
      if(!Object.hasOwn(presets,name))throw Error("Unknown policy example.")
      const definition=compiler.check(source).definitions[name]
      const graph=compiler.graph(source,name)
      if(definition.id!==graph.root)throw Error("The checked example and graph have different identities.")
      const args=descriptor(definition,graph.nodes)
      const interpreted=compiler.evaluate(policy.source,policyName,JSON.stringify(args))
      const wasm=String(policy.invoke(BigInt(args[0]),...args.slice(1).map(Number)))
      const route=Number(wasm)
      if(interpreted.id!==policy.id||interpreted.result!==wasm||!routes[route])
        throw Error("The checked interpreter and emitted Wasm disagree.")
      const device=verifyDevice(compiler,source,name,graph,args[0],route,policy.id)
      by("PolicyRoute").textContent=route+" · "+routes[route]
      by("PolicyRoute").dataset.code=String(route)
      by("PolicyParity").textContent="Checked interpreter "+interpreted.result+" · scalar Wasm "+wasm
      by("PolicyEligibility").textContent=device.stage
      by("PolicyProof").textContent=device.proof
      inputs.replaceChildren()
      for(const [i,value] of args.entries()){
        const key=document.createElement("dt"),val=document.createElement("dd")
        key.textContent=labels[i]
        val.textContent=i===0?value+" · "+bodies[value]:String(value)
        inputs.append(key,val)
      }
      by("PolicyExample").textContent=source
      by("PolicySource").textContent=policy.source
      by("PolicyId").textContent=policy.id
      selected=name
      result.hidden=false
    }catch(problem){
      selected=undefined
      error.textContent=[problem.code,problem.message].filter(Boolean).join(" · ")
      error.hidden=false
    }
  }

  panel.addEventListener("toggle",evaluate)
  select.addEventListener("change",evaluate)
  by("PolicyDownload").onclick=()=>{
    if(enabled&&selected)save(policy.source,policyName+".viz","text/plain")
  }
  by("PolicyDownloadExample").onclick=()=>{
    if(enabled&&selected)save(presets[selected]+"\n",selected+".viz","text/plain")
  }
  return {
    show(active){
      enabled=active===true
      panel.hidden=!enabled
      if(enabled)evaluate()
    },
  }
}
