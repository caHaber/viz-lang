// Exercise the overlay controller without opening a browser or a device.
import assert from "node:assert/strict"
import {createMarkInteraction} from "../web/interaction.js"

let nextFrame=0
const callbacks=new Map()
globalThis.requestAnimationFrame=draw=>{const id=++nextFrame;callbacks.set(id,draw);return id}
globalThis.cancelAnimationFrame=id=>callbacks.delete(id)
function step(time){
  const queued=[...callbacks.values()]
  callbacks.clear()
  for(const draw of queued)draw(time)
}

let motionListener
const motion={
  matches:false,
  addEventListener(type,listener){assert.equal(type,"change");motionListener=listener},
  removeEventListener(type,listener){assert.equal(type,"change");assert.equal(listener,motionListener);motionListener=null},
}
const graphic=[]
const pen=new Proxy({
  measureText:text=>({width:text.length*7}),
}, {
  get(target,key){return target[key]??((...args)=>graphic.push([key,...args]))},
})
const recorded=[],status=[],errors=[],eased=[]
let paints=0
const controller=createMarkInteraction({
  runtime:{selectionEase(easing,t){eased.push([easing,t]);return t*t*(3-2*t)}},
  pen,colors:["0","1","2","3","4","5","6","7"],motion,
  paint(){paints++;controller.draw(420,240)},
  onSelect:selection=>recorded.push(selection),
  announce:(hit,label)=>status.push(hit?[hit.index,label]:null),
  onError:error=>errors.push(error.message),
})
const a={index:1,series:0,pos:[40,60,0],value:[1,2,0]}
const b={index:5,series:1,pos:[180,130,0],value:[4,9,0]}
const note={series:0,index:1,label:"Peak across the whole series",text:"Peak…",point:[40,60],leader:[58,45],bounds:[58,24,120,47]}
const chart={kind:"line",interaction:{select:true,animation:{duration_ms:400,easing:"smoothstep"},
  callouts:[{label:note.label,anchor:{kind:"mark",series:0,index:1}},
    {label:"Current sample",anchor:{kind:"selection"}}]}}
const scene={hits:[a,b],callouts:[note]}
assert.equal(controller.update(chart,scene),undefined)
controller.draw(420,240)
assert.ok(graphic.some(([cmd,x,y])=>cmd==="lineTo"&&x===58&&y===45))
assert.ok(graphic.some(([cmd,text])=>cmd==="fillText"&&text==="Peak…"))
assert.equal(controller.selectMark(0),false,"gaps have no selectable hit")
assert.equal(controller.selectMark(5),false,"series and source index form the key")
assert.equal(controller.selectMark(1),true)
assert.deepEqual(status.at(-1),[1,"Current sample"])
const [left,top,right,bottom]=controller.calloutBounds
assert.ok(right<=note.bounds[0]||left>=note.bounds[2]||bottom<=note.bounds[1]||top>=note.bounds[3],
  "the selection callout keeps the checked static note visible")
const copy=controller.selected
copy.value[0]=Infinity
assert.deepEqual(controller.selected,{index:1,series:0,value:[1,2,0]})
assert.equal(controller.animating,false)
assert.equal(controller.selectMark(5,1),true)
assert.equal(controller.animating,true)
assert.equal(recorded.at(-1).index,5,"the callback describes the chosen observation immediately")
const started=performance.now()
step(started+200)
assert.equal(eased[0][0],"smoothstep")
assert.ok(eased[0][1]>.45&&eased[0][1]<.7)
assert.ok(graphic.some(([cmd,x,y,r])=>cmd==="arc"&&x>40&&x<180&&y>60&&y<130&&r===9))
step(started+500)
assert.equal(callbacks.size,0)
assert.equal(controller.animating,false)
assert.deepEqual(graphic.findLast(command=>command[0]==="arc").slice(1,3),[180,130])

controller.selectMark(1)
assert.equal(callbacks.size,1)
const moved={...a,pos:[80,100,0]}
assert.equal(controller.update(chart,{...scene,hits:[moved,b]}),undefined)
assert.equal(controller.animating,false,"a new layout snaps to the same selected key")
assert.equal(callbacks.size,0)
controller.draw(420,240)
assert.deepEqual(graphic.findLast(command=>command[0]==="arc").slice(1,3),[80,100])
assert.equal(typeof controller.update(chart,{...scene,hits:[b]}),"function","a lost hit clears on the new layout")
assert.equal(controller.selected,null)
controller.update(chart,scene)
motion.matches=true
const touch=(type,x=40,id=7)=>({type,clientX:x,clientY:60,pointerId:id,pointerType:"touch",isPrimary:true,button:0})
controller.start(touch("pointerdown"),a)
assert.equal(controller.end(touch("pointerup",40,8),a),false)
controller.move(touch("pointermove",65))
assert.equal(controller.end(touch("pointerup"),a),false,"scroll or drag does not pin")
controller.start(touch("pointerdown"),a)
assert.equal(controller.end(touch("pointercancel"),a),false)
controller.start(touch("pointerdown"),a)
assert.equal(controller.end(touch("pointerup"),a),true)
assert.equal(controller.selectMark(5,1),true)
assert.equal(controller.animating,false,"reduced motion snaps")
motion.matches=false
controller.selectMark(1)
assert.equal(controller.animating,true)
motionListener({matches:true})
assert.equal(controller.animating,false)
assert.equal(callbacks.size,0)
assert.equal(controller.clear(),true)
assert.equal(recorded.at(-1),null)
assert.equal(controller.clear(),false)
assert.ok(paints>5)
assert.deepEqual(errors,[])
controller.update({...chart,resident:{}},scene)
assert.equal(controller.selectMark(1),false,"resident charts keep independent interaction")
const key=(value,kind="i64",column="specimen")=>({value,kind,column})
const keyed=(values,options={})=>({
  ...chart,interaction:{...chart.interaction,key:"specimen"},
  series:[{name:"signal",points:values.map(()=>[1,2,0])}],
  selection_keys:{column:"specimen",kind:"i64",values},...options,
})
const oldKeys=keyed(["9223372036854775807","-9223372036854775808"])
const oldHit={...a,index:0}
const reorderedHit={...oldHit,index:1,pos:[240,155,0],value:[1,4,0]}
controller.update(oldKeys,{hits:[oldHit]})
controller.draw(420,240)
assert.equal(controller.selectKey(key(9223372036854775807)),false)
assert.equal(controller.selectKey(key("9223372036854775807","string")),false)
assert.equal(controller.selectKey(key("9223372036854775807","i64","other")),false)
assert.equal(controller.selectKey(key("-9223372036854775808")),false,"a checked key can refer to a gap")
assert.equal(controller.selectKey(key("9223372036854775807")),true)
const original=controller.selected
original.key.value="0"
assert.deepEqual(controller.selected.key,key("9223372036854775807"))
const reordered=keyed([...oldKeys.selection_keys.values].reverse())
const transfer=controller.update(reordered,{hits:[reorderedHit]})
assert.equal(typeof transfer,"function")
assert.equal(recorded.at(-1).index,0,"callbacks wait until the owner commits the draw")
controller.draw(420,240)
transfer()
assert.deepEqual(recorded.at(-1),{index:1,series:0,value:[1,4,0],key:key("9223372036854775807")})
assert.equal(controller.animating,true)
step(performance.now()+200)
assert.ok(graphic.some(([op,x,y,r])=>op==="arc"&&x>40&&x<240&&y>60&&y<155&&r===9))
const same=controller.update(reordered,{hits:[reorderedHit]},true)
assert.equal(same,undefined)
assert.equal(controller.animating,false)
assert.equal(callbacks.size,0)
assert.deepEqual(controller.selected,recorded.at(-1))
assert.equal(controller.update(keyed(["0","0"]),{hits:[reorderedHit]})!=null,true)
assert.equal(controller.enabled,false)
assert.equal(controller.selected,null)
assert.equal(controller.selectMark(1),false)
for(const bad of ["+1","01","-0","1\n","9223372036854775808","-9223372036854775809"]){
  controller.update(keyed([bad,"1"]),{hits:[oldHit]})
  assert.equal(controller.enabled,false,bad)
}
const strings=keyed(["é","é"])
strings.selection_keys.kind="string"
controller.update(strings,{hits:[oldHit,reorderedHit]})
assert.equal(controller.selectKey(key("é","string")),true)
assert.equal(controller.selected.index,1)
assert.equal(controller.selectKey(key("é","string")),true)
assert.equal(controller.selected.index,0)
assert.equal(typeof controller.update({...strings,series:[{...strings.series[0],name:"another"}]},{hits:[oldHit]}),"function")
assert.equal(controller.selected,null)
const owner={...strings,execution:{name:"sample",id:"first"}}
controller.update(owner,{hits:[oldHit,reorderedHit]})
assert.equal(controller.selectKey(key("é","string")),true)
const notice=controller.update({...owner,execution:{name:"sample",id:"second"}},{hits:[oldHit,reorderedHit]})
assert.equal(typeof notice,"function")
notice()
assert.equal(recorded.at(-1),null,"a matching column and key in a different definition does not transfer")
assert.equal(controller.selected,null)
controller.destroy()
assert.equal(motionListener,null)
assert.equal(callbacks.size,0)
console.log("Reference interaction overlay lifecycle, exact hits, pointer cancellation and reduced motion passed")

// Wire createView against a minimal DOM and a recording WebGPU command queue.
// Real pixels, device failure and browser input have separate browser tests.
// Count layout/base draws separately from the overlay before stepping time.
const {createView}=await import("../web/view.js")
let resize
const makeNode=()=>{
  const attrs=new Map()
  return {
    attrs,style:{},width:420,height:240,clientWidth:420,clientHeight:240,
    offsetWidth:100,offsetHeight:50,
    getContext:type=>type==="webgpu"?context:pen,
    after(){},remove(){},
    cloneNode:()=>makeNode(),
    replaceChildren(...children){this.children=children},
    setAttribute(key,value){attrs.set(key,value)},
    removeAttribute(key){attrs.delete(key)},
    addEventListener(){},
    getBoundingClientRect(){return {left:0,top:0,width:this.clientWidth,height:this.clientHeight}},
    focus(){this.focused=true},
  }
}
globalThis.window={devicePixelRatio:1}
globalThis.document={createElement:makeNode}
globalThis.getComputedStyle=()=>({position:"static"})
globalThis.ResizeObserver=class{constructor(callback){resize=callback}observe(){}disconnect(){}}
let submissions=0
const noop=()=>{}
const resource={destroy:noop,createView:noop}
const context={configure:noop,unconfigure:noop,getCurrentTexture:()=>resource}
Object.defineProperty(globalThis,"navigator",{configurable:true,value:{gpu:{getPreferredCanvasFormat:()=>"rgba8unorm"}}})
globalThis.GPUShaderStage={VERTEX:1}
globalThis.GPUBufferUsage={UNIFORM:1,COPY_DST:2}
globalThis.GPUTextureUsage={RENDER_ATTACHMENT:1}
const device={
  createBuffer:()=>resource,createTexture:()=>resource,
  createShaderModule:noop,createBindGroupLayout:noop,createBindGroup:noop,createPipelineLayout:noop,
  createRenderPipeline:noop,pushErrorScope:noop,popErrorScope:noop,lost:new Promise(()=>{}),
  queue:{writeBuffer:noop,submit(){submissions++}},
  createCommandEncoder:()=>({beginRenderPass:()=>({setBindGroup:noop,end:noop}),finish:noop}),
}
const host=makeNode()
let layouts=0,draws=0
const picks=[],pins=[]
const view=await createView(host,{
  device:async()=>device,
  layout(){layouts++;return {...scene,labels:[],lines:new Float32Array(),triangles:new Float32Array(),dots:new Float32Array()}},
  selectionEase(easing,t){assert.equal(easing,"smoothstep");return t},
},{onPick:h=>picks.push(h?.index),onSelect:h=>pins.push(h?.index),onChange:()=>draws++})
const model={...chart,title:"Test data",axes:["x","y"],series:[{name:"a"},{name:"b"}]}
view.update(model)
const [,overlay,,,accessibility]=host.children
assert.equal(overlay.attrs.get("aria-keyshortcuts"),"Enter Space Escape")
assert.equal(overlay.style.touchAction,"pan-y")
const press=key=>overlay.onkeydown({key,preventDefault(){}})
press("ArrowRight");press("Enter")
assert.equal(pins.at(-1),1)
assert.equal(accessibility.attrs.get("role"),"status")
assert.match(accessibility.textContent,/Pinned observation.*Current sample.*Peak across/s)
press("ArrowRight")
assert.equal(picks.at(-1),5)
assert.equal(view.selectedMark.index,1)
press(" ")
assert.equal(view.selectedMark.index,5)
assert.equal(view.selectionAnimating,true)
assert.equal(typeof view.selection,"function","linked inspection API is unchanged")
step(performance.now()+180)
assert.equal(layouts,1)
assert.equal(draws,1,"selection repaint leaves base geometry and presentation alone")
assert.equal(submissions,1,"selection never resubmits the base mesh")
resize()
assert.equal(view.selectedMark.index,5)
assert.equal(view.selectionAnimating,false)
assert.equal(layouts,2)
assert.equal(draws,2)
press("Escape")
assert.equal(view.selectedMark,null)
const onA=type=>({...touch(type),clientX:40,clientY:60})
overlay.onpointerdown(onA("pointerdown"))
overlay.onpointercancel(onA("pointercancel"))
assert.equal(view.selectedMark,null)
overlay.onpointerdown(onA("pointerdown"))
overlay.onpointerup(onA("pointerup"))
assert.equal(view.selectedMark.index,1)
assert.equal(overlay.focused,true)
assert.equal(view.clearSelection(),true)
assert.equal(view.selectedMark,null)
view.update({...model,interaction:undefined})
assert.equal(accessibility.attrs.has("role"),false)
assert.equal(view.selectMark(1),false)
assert.ok(!overlay.attrs.has("aria-keyshortcuts"))
const keyedModel=keyed(["alpha","beta"],{title:"Keyed host",axes:["x","y"]})
keyedModel.selection_keys.kind="string"
view.update(keyedModel)
assert.equal(typeof view.selectKey,"function")
assert.equal(accessibility.attrs.get("role"),"status")
view.clear()
assert.equal(accessibility.attrs.has("role"),false)
view.destroy()
assert.equal(callbacks.size,0)
console.log("createView pins independently of hover, preserves resize identity and avoids base redraws")
