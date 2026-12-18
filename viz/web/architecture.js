import {createRuntime,camera,webGPU,showWebGPUError} from "./engine.js"
import {numericInspector,numericDetails} from "./architecture-ir.js"
import {policyInspector} from "./architecture-policy.js"
import {applyPalette} from "./palettes.js"

const architectureStudies=/*ARCHITECTURE*/null

;(async()=>{
  const by=id=>document.getElementById("architecture"+id)
  const study=by("Study"),host=by("Plot"),editor=by("Editor")
  const colors=applyPalette("coast")
  const [blue,mint,,orange,ink,grid,paper]=colors
  const tabs=[...document.querySelectorAll("[data-arch]")]
  const neighboring=location.protocol==="file:"||location.pathname.endsWith(".html")
  if(neighboring){
    for(const id of ["Gallery","Home"])by(id).href="./examples.html"
    by("Braid").href="./viz-lang-Studio.html#braid"
  }
  const fmt=n=>n.toLocaleString("en-US",{maximumSignificantDigits:6})
  const ns="http://www.w3.org/2000/svg"
  const native=(tag,parent,text)=>{
    const child=document.createElement(tag)
    if(text!==undefined)child.textContent=text
    parent.append(child)
    return child
  }
  const vector=(tag,parent,attrs={},text)=>{
    const child=document.createElementNS(ns,tag)
    for(const [key,value] of Object.entries(attrs))child.setAttribute(key,value)
    if(text!==undefined)child.textContent=text
    parent.append(child)
    return child
  }
  const save=(text,file,type)=>{
    const url=URL.createObjectURL(new Blob([text],{type}))
    const a=document.createElement("a")
    a.href=url;a.download=file;a.click()
    setTimeout(()=>URL.revokeObjectURL(url),1000)
  }
  function error(e){
    by("Error").hidden=!e
    by("Error").textContent=e?[e.code,e.message||String(e)].filter(Boolean).join(" · "):""
  }
  // Keep the checked geometry on a WebGPU surface. SVG hosts text, accessible
  // controls and selection highlights and doubles as a vector export.
  const surface=document.createElement("canvas")
  surface.setAttribute("aria-hidden","true")
  const pigments=[...colors]
  pigments[6]="#fffefa"
  let engine,stopped=false
  function unavailable(reason){
    if(stopped)return
    stopped=true
    requestId++
    engine?.destroy()
    state=diagram=null
    delete host.dataset.renderer
    study.dataset.ready="false"
    host.setAttribute("aria-busy","false")
    by("Kind").textContent="WebGPU unavailable"
    by("Status").textContent="Drawing stopped"
    policy?.show(false)
    by("Results").hidden=true
    for(const el of study.querySelectorAll("button,input,select"))el.disabled=true
    showWebGPUError(host,reason)
  }
  const draftMap=new Map()
  let runtime,example,state,choice,diagram,numeric,policy,requestId=0,lastWidth=0
  const traceFocus=by("TraceFocus"),traceSource=by("TraceSource"),traceName=by("TraceName")
  const kinds={flow:"Flowchart",sankey:"Sankey",matrix:"Dependency matrix"}
  const label=id=>{
    const key=diagram.nodes[id].label
    return state.trace?.graph.nodes[key]?.label??key
  }
  const selectionName=(i)=>{
    if(i<diagram.nodes.length)return label(i)
    const edge=diagram.edges[i-diagram.nodes.length]
    return label(edge.source)+" → "+label(edge.target)
  }
  function display(){
    const {nodes,edges}=diagram, n=nodes.length
    const current=choice<n?nodes[choice]:null
    const item=edges[choice-n]
    const names=by("Neighbors"),counts=by("Counts")
    by("Results").dataset.generator=String(choice)
    names.replaceChildren()
    counts.replaceChildren()
    by("Number").textContent=(current?"Node ":"Edge ")+(current?choice+1:choice-n+1)+" / "+(current?n:edges.length)
    by("Label").textContent=selectionName(choice)
    const node=current&&state.trace?.graph.nodes[current.label]
    const step=current&&state.ir&&numericDetails(state.ir,choice)
    by("NodeId").hidden=!node&&!step
    if(step){
      by("NodeId").textContent=step.location
      by("NodeId").title=state.ir.plan.definition_id
    }
    by("TraceMove").hidden=!node||node.id===state.trace.focus
    if(node){
      by("NodeId").textContent=node.id+" · "+node.hash.slice(0,12)
      by("NodeId").title=node.hash
    }
    const stat=(key,value)=>{native("dt",counts,key);native("dd",counts,fmt(value))}
    const link=(id,description)=>{
      const button=native("button",names,description)
      button.type="button"
      native("span",button,"↗").setAttribute("aria-hidden","true")
      button.onclick=()=>select(id,true)
    }
    if(current){
      const from=edges.filter(e=>e.target===choice)
      const to=edges.filter(e=>e.source===choice)
      by("Note").textContent=step?step.description:node?[node.kind.replaceAll("_"," "),node.expression,
        node.metadata?.symbol,node.metadata?.bins&&node.metadata.bins+" bins",
        node.metadata?.precision].filter(Boolean).join(" · "):state.stock?example.notes[choice]:
        "Node "+current.id+" in the current dataset. Choose a connection to inspect its source row."
      if(step){
        native("dt",counts,"Value")
        native("dd",counts,step.value)
        if(step.fact){
          native("dt",counts,"Inferred result class")
          native("dd",counts,step.fact)
          if(step.operands?.every(Boolean)){
            native("dt",counts,"Operand classes")
            native("dd",counts,step.operands.join(" / "))
          }
          native("dt",counts,"Operand class policy").className="arch-fact-policy"
          const policy=native("dd",counts)
          policy.className="arch-fact-policy"
          native("span",policy,step.classPolicy.symbol)
          native("code",policy,step.classPolicy.definition_id)
          if(step.skipped||step.failed)
            by("Note").textContent+=" The inferred class describes successful evaluation."
        }
        if(step.guard){
          native("dt",counts,"Finite result test")
          const check=native("dd",counts,step.guard.required?"Retained":"Omitted")
          check.title=step.policy.symbol+" · "+step.policy.definition_id
          by("Note").textContent+=" · "+step.policy.symbol+" · "+step.policy.definition_id.slice(0,12)
        }
        stat("Inputs",from.length)
        stat("Consumers",to.length)
      }else if(node){
        stat("Dependencies shown",from.length)
        stat("Consumers shown",to.length)
      }else if(state.stock&&example.measurement&&(choice===1||choice===2)){
        const data=example.measurement
        const kernel=by("Kernel").value,metric=by("Percentile").value
        const result=data.kernels[kernel][choice===1?"cranelift":"llvm"]
        for(const [key,value] of [
          [kernel+" · "+metric,"ARM64"],
          ["First JIT call",fmt(result.jit_first_call_ns[metric])+" ns"],
          ["ARM64 object",fmt(result.objects[data.target])+" B"],
          ["x86-64 object",fmt(result.objects["x86_64-unknown-linux-gnu"])+" B"],
          ["Process peak",(result.jit_peak_bytes/1048576).toFixed(1)+" MiB"],
        ]){
          native("dt",counts,key)
          native("dd",counts,value)
        }
      }else if(diagram.kind!=="flow"){
        stat(diagram.kind==="matrix"?"Calls received":"Incoming",current.incoming)
        stat(diagram.kind==="matrix"?"Calls made":"Outgoing",current.outgoing)
      }
      native("small",names,"Connections")
      for(const e of [...new Set([...to,...from])]){
        const id=n+edges.indexOf(e)
        link(id,(e.source===choice?"To "+label(e.target):"From "+label(e.source))+
          (diagram.kind==="flow"?"":" · "+fmt(e.weight)))
      }
      if(!from.length&&!to.length)native("p",names,"No visible connections.")
    }else{
      by("Note").textContent=state.trace||state.ir?nodes[item.target].label+" depends on "+nodes[item.source].label+".":
        item.feedback?"This link returns to a previous stage. A cycle is valid in a flowchart.":
        diagram.kind==="matrix"?"Each caller appears on a row. Its dependency appears in the column.":
        diagram.kind==="sankey"?"Ribbon width is proportional to this edge’s share of the flow.":
        "This arrow connects the two named stages. Select an endpoint to inspect it."
      if(!state.trace&&!state.ir)stat(state.chart.axes[2]||"Weight",item.weight)
      stat("Edge slot",item.slot)
      const details=state.stock&&example.details?.[item.slot]
      if(details){
        const list=native("ul",names)
        list.tabIndex=0
        for(const text of details)native("li",list,text)
      }
      link(item.source,"Source · "+label(item.source))
      link(item.target,"Target · "+label(item.target))
    }
    for(const g of host.querySelectorAll("[data-index]")){
      const i=Number(g.dataset.index),active=i===choice
      const edge=i>=n?edges[i-n]:null
      const related=edge?(current&&(edge.source===choice||edge.target===choice)):
        (item&&(item.source===i||item.target===i))
      const box=g.querySelector(".arch-box"),line=g.querySelector(".arch-line,.arch-ribbon")
      g.setAttribute("aria-pressed",String(active))
      g.setAttribute("tabindex",active?"0":"-1")
      if(box){
        if(state.ir){
          const detail=numericDetails(state.ir,i)
          const value=g.querySelector(".arch-slot-value")
          value.textContent=detail.short
          g.setAttribute("aria-label",selectionName(i)+" · "+detail.value)
          box.setAttribute("fill",detail.failed?"#ffdeca":box.dataset.base)
          g.setAttribute("opacity",detail.skipped?".56":"1")
        }
        box.setAttribute("stroke",active?orange:related?blue:box.dataset.stroke)
        box.setAttribute("stroke-width",active?3:related?2:1.25)
      }
      if(line){
        g.dataset.highlight=String(!!(active||related))
        if(line.classList.contains("arch-ribbon")){
          line.setAttribute("fill",active?orange:line.dataset.color)
          line.setAttribute("opacity",active?".94":related?".83":".56")
        }else{
          line.setAttribute("stroke",active?orange:line.dataset.color)
          line.setAttribute("opacity",active||related?"1":".68")
        }
      }
    }
  }
  function costs(){
    const data=state?.stock&&example.measurement
    by("Results").hidden=!data
    if(!data)return
    const kernel=by("Kernel").value,metric=by("Percentile").value
    const body=by("Costs")
    body.replaceChildren()
    by("ResultsCaption").textContent=kernel+" · "+(metric==="p50"?"median":"95th percentile")
    by("Expression").textContent=example.kernels[kernel]
    by("ResultScope").textContent=data.rounds+" first builds, "+data.compiles*data.rounds+
      " repeat builds per generator. Each method ran "+data.samples*data.rounds+" timed batches. These measurements come from the Pi."
    for(const [label,field,unit] of [
      ["First JIT","jit_first_ns","ms"],["Repeat JIT","jit_repeat_ns","ms"],
      ["Re-emit object","object_repeat_ns","ms"],["Link object","link_ns","ms"],
      ["JIT batch","jit_batch_ns","µs"],["Linked batch","aot_batch_ns","µs"],
    ]){
      const row=native("tr",body)
      native("th",row,label+" · "+unit).scope="row"
      for(const backend of ["cranelift","llvm","c"]){
        const ns=data.kernels[kernel][backend][field]?.[metric]
        native("td",row,ns==null?"—":(ns/(unit==="ms"?1e6:1e3)).toFixed(3))
      }
    }
  }
  function select(i,focus=false){
    if(!diagram)return
    const count=diagram.nodes.length+diagram.edges.length
    choice=(i+count)%count
    display()
    if(focus)host.querySelector('[data-index="'+choice+'"]')?.focus({preventScroll:true})
    if((state.trace||state.ir)&&host.scrollWidth>host.clientWidth){
      const selected=host.querySelector('[data-index="'+choice+'"]').getBoundingClientRect()
      host.scrollLeft+=(selected.x+selected.width/2)-(host.getBoundingClientRect().x+host.clientWidth/2)
    }
    if(state.ir&&host.scrollHeight>host.clientHeight){
      const chosen=host.querySelector('[data-index="'+choice+'"]').getBoundingClientRect()
      const viewport=host.getBoundingClientRect()
      if(chosen.top<viewport.top||chosen.bottom>viewport.bottom)
        host.scrollTop+=(chosen.top+chosen.height/2)-(viewport.top+viewport.height/2)
    }
  }
  function interactive(parent,i){
    const g=vector("g",parent,{role:"button","data-index":i,"aria-label":selectionName(i)})
    vector("title",g,{},selectionName(i))
    g.onclick=()=>select(i)
    g.onkeydown=e=>{
      const count=diagram.nodes.length+diagram.edges.length
      const options={ArrowLeft:i-1,ArrowUp:i-1,ArrowRight:i+1,ArrowDown:i+1,Home:0,End:count-1,Enter:i," ":i}
      if(Object.hasOwn(options,e.key)){e.preventDefault();select(options[e.key],true)}
    }
    return g
  }
  const box=(g,[x,y,r,b],color,border,rx=0)=>{
    const attrs={x,y,width:r-x,height:b-y,rx,fill:color,stroke:border,"data-stroke":border,class:"arch-box"}
    return vector("rect",g,attrs)
  }
  const text=(g,x,y,content,size,color=ink,anchor="middle",bold=false,mono=false)=>{
    const attrs={x,y,fill:color,"text-anchor":anchor,"dominant-baseline":"central",
      "font-family":mono?"monospace":"Arial, sans-serif","font-size":size,"font-weight":bold?600:400}
    return vector("text",g,attrs,content)
  }
  function fit(g,x,y,caption,w,size,color=ink,anchor="middle"){
    const limit=Math.max(3,Math.floor(w/(size*.55)))
    const points=Array.from(caption)
    const shown=points.length>limit?points.slice(0,limit-1).join("")+"…":caption
    const t=text(g,x,y,shown,size,color,anchor,true)
    if(t.getComputedTextLength()>w){t.setAttribute("textLength",w);t.setAttribute("lengthAdjust","spacingAndGlyphs")}
    return t
  }
  function graphNode(g,node){
    const [l,t,r,b]=node.bounds,x=(l+r)/2,y=(t+b)/2
    const {id,layer}=node
    const label=state.trace?state.trace.graph.nodes[node.label].label.replace(/^std::\w+::/,"").replaceAll("_"," "):node.label
    if(diagram.kind==="sankey"){
      box(g,node.bounds,layer===0?ink:blue,blue,2)
      const end=node.outgoing===0
      const name=label+" · "+fmt(Math.max(node.incoming,node.outgoing))
      const vertical=diagram.vertical
      const max=vertical?Math.max(42,r-l-4):Math.min(166,diagram.viewport[0]/3-24)
      const tx=vertical?x:end?l-9:r+9
      const ty=vertical?end?t-16:b+16:y
      const stacked=vertical&&name.length*7>max
      const lines=stacked?[label.replace(/ bins$/,""),fmt(Math.max(node.incoming,node.outgoing))]:[name]
      lines.forEach((line,i)=>{
        const tag=fit(g,tx,ty+(stacked?(end?i-1:i)*15:0),line,max,vertical?12:14,ink,vertical?"middle":end?"end":"start")
        tag.setAttribute("paint-order","stroke")
        tag.setAttribute("stroke","#fffefa")
        tag.setAttribute("stroke-width","5")
        tag.setAttribute("stroke-linejoin","round")
      })
    }else{
      const dark=state.ir?node.incoming===0:layer===0
      const color=dark?"#fff":ink
      const fill=dark?blue:node.outgoing===0?"#c3eee5":"#fffefa"
      // The focus outline follows the square corners of the checked GPU mesh.
      const rect=box(g,node.bounds,fill,blue)
      // Allow six letters in a 44 px portrait node. The text fitter
      // measures the actual face and fits wider words within the border.
      const w=r-l-(diagram.vertical&&r-l<56?6:8),font=w>124?15:w<65?11:13
      const short={"Brushable projection":"Project","linked selected":"Select","linked bin":"Bin",
        "Samples z":"Z input","Linked distribution":"Counts","Eligible GPU kernel":"GPU",
        "Checked graph":"Check graph","JIT or ELF":"JIT ELF","Optional Rust":"Rust opt.","Portable CPU":"Wasm CPU","CPU layout":"Layout","Evaluate":"Eval"}
      const visible=state.stock&&w<73&&Object.hasOwn(short,label)?short[label]:label
      const split=visible.indexOf(" ")
      if(state.ir){
        rect.dataset.base=fill
        const operation=visible.replace(/^\d+ · /,"")
        fit(g,x,y-8,w<110?operation:visible,w,Math.min(font,13),color)
        const value=text(g,x,y+9,"",w<77?10:12,dark?mint:blue,"middle",true,true)
        value.setAttribute("class","arch-slot-value")
      }else if(split>0&&visible.length*font*.57>w){
        fit(g,x,y-8,visible.slice(0,split),w,font,color)
        fit(g,x,y+8,visible.slice(split+1),w,font,color)
      }else fit(g,x,y,visible,w,font,color)
      if(node.incoming>0)vector("circle",g,{cx:diagram.vertical?x:l,cy:diagram.vertical?t:y,r:3,fill:blue})
      if(node.outgoing>0)vector("circle",g,{cx:diagram.vertical?x:r,cy:diagram.vertical?b:y,r:3,fill:blue})
    }
  }
  function graphEdge(g,e){
    const [start,one,two,end]=e.curve
    const ribbon=diagram.kind==="sankey"
    const delta=([x,y],v)=>diagram.vertical?[x+v,y]:[x,y+v]
    const half=e.thickness/2
    const path="M"+start+"C"+one+" "+two+" "+end
    if(ribbon){
      const color=[blue,"#42bda8","#e59d6a","#84cfd4","#5a76cc"][e.source===0?e.target:e.source]||blue
      const [a,b,c,d]=e.curve.map(p=>delta(p,half))
      const [v,u,t,s]=e.curve.map(p=>delta(p,-half))
      vector("path",g,{d:"M"+a+"C"+b+" "+c+" "+d+" L"+s+"C"+t+" "+u+" "+v+"Z",
        fill:color,class:"arch-ribbon","data-color":color})
    }else{
      const color=e.feedback?orange:blue
      const attrs={d:path,class:"arch-line","data-color":color,stroke:color,"stroke-width":Math.min(3,e.thickness),
        "stroke-linecap":"round",fill:"none","marker-end":e.feedback?"url(#returnArrow)":"url(#goArrow)"}
      if(e.feedback)attrs["stroke-dasharray"]="6 5"
      vector("path",g,attrs)
    }
    vector("path",g,{d:path,stroke:"transparent","stroke-width":20,fill:"none"})
  }
  function drawMatrix(svg){
    const {nodes,edges}=diagram
    const [l,t,r,b]=nodes[0].bounds
    const size=b-t, top=t, left=r+4
    const small=size<49
    for(const node of nodes){
      const i=node.id,g=interactive(svg,i)
      const y=top+(i+.5)*size,x=left+(i+.5)*size
      box(g,[l,y-size*.39,r-2,y+size*.39],paper,grid,4)
      fit(g,r-8,y,node.label,r-l-9,small?11:13,ink,"end")
      if(small){
        const header=fit(g,x-7,top-7,node.label,55,11,ink,"start")
        header.setAttribute("transform","rotate(-52 "+(x-7)+" "+(top-7)+")")
      }else fit(g,x,top-16,node.label,size-4,13)
      for(let j=0;j<nodes.length;j++)
        vector("rect",svg,{x:left+j*size+2,y:top+i*size+2,width:size-4,height:size-4,fill:"#edf1ed",rx:3,class:"arch-matrix-base"})
    }
    const peak=Math.max(...edges.map(e=>e.weight))
    edges.forEach((e,i)=>{
      const g=interactive(svg,nodes.length+i)
      const [x,y,r,b]=e.cell,ratio=peak?e.weight/peak:0
      const color=ratio>.65?blue:ratio>.3?"#55c1b3":mint
      box(g,e.cell,color,color,3)
      text(g,(x+r)/2,(y+b)/2,fmt(e.weight),small?12:16,ratio>.65?"white":ink,"middle",true,true)
    })
  }
  function paint(current){
    const available=Math.max(280,Math.floor(host.clientWidth))
    let width=available
    let height=current.chart.kind==="matrix"?Math.max(305,Math.min(510,width*.80)):
      width<620?(current.chart.kind==="sankey"?406:example.id.endsWith("review")?512:424):
      Math.min(460,Math.max(326,Math.round(width*.41)))
    const {trace}=current
    if(trace){
      // A centered view has one rank of inputs and one of consumers. Allow
      // horizontal scrolling inside the figure for unusually wide fan-out.
      const count=Math.max(trace.inputs,trace.outputs)
      if(width<620)width=Math.max(width,Math.min(620,12+count*64))
      height=width>=620?Math.max(342,count*68+24):Math.max(374,width+1)
    }
    if(current.ir){
      const {categories,rows}=current.ir.data
      const depth=categories.map(()=>0)
      for(const [from,to] of rows)depth[to]=Math.max(depth[to],depth[from]+1)
      const ranks=1+Math.max(...depth)
      if(new Set(rows.map(r=>r[0])).size===rows.length&&rows.length+1===depth.length){
        for(const [from,to] of [...rows].reverse())depth[from]=depth[to]-1
      }
      const across=Math.max(...depth.map(rank=>depth.filter(r=>r===rank).length))
      if(width<620&&across<=6){
        width=Math.max(width,20+across*68)
        height=Math.max(430,ranks*93,width+1)
      }else{
        width=Math.max(620,width,ranks*155)
        height=Math.max(345,across*75)
      }
    }
    const scene=runtime.layout(current.chart,width,height)
    if(!scene.diagram)throw Error("Choose flow, sankey or matrix for this page.")
    state=current;diagram=scene.diagram;lastWidth=available
    if(stopped)return
    const scale=Math.min(devicePixelRatio||1,2,4096/Math.max(width,height))
    const layers=document.createElement("div")
    layers.className="arch-layers"
    layers.style.width=width+"px"
    layers.style.height=height+"px"
    surface.width=Math.round(width*scale)
    surface.height=Math.round(height*scale)
    layers.append(surface)
    host.replaceChildren(layers)
    engine.draw(scene,camera(width,height,false,{zoom:1,yaw:0,pitch:0}))
    host.dataset.renderer="WebGPU"
    const title=state.ir?"Inside "+state.ir.name:trace?"Inside "+trace.name:state.stock?example.title:state.chart.title||state.name
    const svg=vector("svg",layers,{xmlns:ns,role:"group","aria-label":title+
      ". Use arrow keys to select a node or connection.",viewBox:"0 0 "+width+" "+height,width,height})
    if(width>available)svg.style.width=width+"px"
    if(example.trace)traceFocus.disabled=!trace
    vector("title",svg,{},title)
    if(diagram.kind==="matrix")drawMatrix(svg)
    else{
      const defs=vector("defs",svg)
      for(const [id,fill] of [["goArrow",blue],["returnArrow",orange]]){
        const marker=vector("marker",defs,{id,markerWidth:14,markerHeight:14,refX:13,refY:7,
          markerUnits:"userSpaceOnUse",orient:"auto"})
        vector("path",marker,{d:"M1 1 13 7 1 13 4 7Z",fill})
      }
      const count=diagram.nodes.length
      diagram.edges.forEach((e,i)=>graphEdge(interactive(svg,count+i),e))
      diagram.nodes.forEach(node=>graphNode(interactive(svg,node.id),node))
    }
    costs()
    policy.show(state.stock&&example.id==="architecture")
    select(current.choice??example.start)
    const def=state.definition
    by("Kind").textContent=state.ir?"f64 · "+state.ir.plan.steps.length+" instructions":(state.stock&&example.measurement?"CPU experiment · ":"")+kinds[diagram.kind]+" · "+diagram.edges.length+" edges"
    by("Title").textContent=title
    by("Context").textContent=(trace||state.stock?example.context:"Private diagram · The displayed geometry comes from your last successful check.")+
      (width>available?" Scroll across the diagram or use the arrow keys to reach all nodes.":"")
    by("Status").textContent="Diagram checked in Wasm · "+state.name+" · WebGPU"
    by("Id").textContent=def.slice(0,10)
    by("Id").title=def
    by("Command").textContent=(state.ir?"viz ir "+state.ir.name+".viz "+state.ir.name+" --flow > "+state.name+".json\n":trace?"viz graph "+trace.name+".viz "+trace.name+" --flow "+trace.focus+" > "+state.name+".json\n":"")+
      "viz plot "+state.name+".viz "+state.name+" "+state.name+".json"
    by("File").textContent=state.name+".viz"
    by("SaveSvg").disabled=false
    by("Edit").disabled=false
    study.dataset.ready="true"
    study.dataset.study=example.id
    host.setAttribute("aria-busy","false")
  }
  async function check(source,dataText,stock=false,trace=null,ir=null){
    const id=++requestId
    by("Run").disabled=true
    error()
    try{
      if(new TextEncoder().encode(source).length>65536||new TextEncoder().encode(dataText).length>262144)throw Error("Use at most 64 KiB of source and 256 KiB of diagram data.")
      const data=JSON.parse(dataText)
      if(!Array.isArray(data?.rows)||!Array.isArray(data.categories)||data.rows.length>256||data.categories.length>64)
        throw Error("Supply rows and categories arrays with at most 256 edges and 64 node labels.")
      const report=runtime.compiler.check(source)
      const charts=Object.entries(report.definitions).filter(([,d])=>d.kind==="chart")
      if(charts.length!==1)throw Error("Keep one chart definition in this editor.")
      const [[name,definition]]=charts
      if(stock&&definition.id!==example.definition)throw Error("The built-in diagram and compiler differ.")
      const chart=await runtime.prepare(source,name,data.rows,data.categories)
      if(id!==requestId)return
      if(!Object.hasOwn(kinds,chart.kind))throw Error("Choose flow, sankey or matrix for this page.")
      paint({chart,name,definition:definition.id,stock,source,dataText,trace,ir,
        choice:ir?ir.run.failure?.details.slot??ir.plan.result:trace?data.categories.indexOf(trace.focus):stock?example.start:0})
      if(example.numeric&&!ir)numeric.detach()
      return true
    }catch(e){
      if(id!==requestId)return
      if(trace||ir)throw e
      error(e)
    }finally{if(id===requestId)by("Run").disabled=false}
  }
  const dataString=data=>'{\n  "categories": '+JSON.stringify(data.categories)+',\n  "rows": [\n    '+
    data.rows.map(row=>JSON.stringify(row)).join(",\n    ")+'\n  ]\n}\n'
  function traceError(e){
    by("TraceError").hidden=!e
    by("TraceError").textContent=e?[e.code,e.message||String(e)].filter(Boolean).join(" · "):""
  }
  async function traceChart({source,name,focus,root}){
    const target=example
    traceError()
    try{
      if(new TextEncoder().encode(source).length>65536)throw Error("Use at most 64 KiB of source.")
      const {definitions}=runtime.compiler.check(source)
      if(!Object.hasOwn(definitions,name)||definitions[name].kind!=="chart")
        throw Error("Choose a chart name defined in this source.")
      const graph=runtime.compiler.graph(source,name)
      if(root&&graph.root!==root)throw Error("The chart definition has changed.")
      const connected=new Set()
      for(const node of Object.values(graph.nodes)){
        for(const from of node.dependencies){
          if(!Object.hasOwn(graph.nodes,from))continue
          connected.add(from)
          connected.add(node.id)
        }
      }
      focus??=["links/histogram","marks/0/geometry","backend/kernel",...connected].find(id=>connected.has(id))
      const data=runtime.compiler.graphFlow(source,name,focus)
      const center=data.categories.indexOf(focus)
      const inputs=data.rows.filter(([,to])=>to===center).length
      const outputs=data.rows.filter(([from])=>from===center).length
      const trace={source,name,focus,graph,inputs,outputs}
      const dataText=dataString(data)
      if(!await check(target.source,dataText,true,trace)||target!==example)return
      by("Source").value=target.source
      by("Data").value=dataText
      traceFocus.replaceChildren()
      for(const [id,node] of Object.entries(graph.nodes)){
        const option=native("option",traceFocus,id+" · "+node.label)
        option.value=id
        option.disabled=!connected.has(id)
      }
      traceFocus.value=focus
      traceFocus.disabled=false
    }catch(e){
      if(example!==target)return
      if(state?.trace)traceFocus.value=state.trace.focus
      traceError(e)
    }
  }
  function moveTrace(focus){
    if(!state.trace)return
    return traceChart({...state.trace,focus})
  }
  function restoreChart(){
    traceSource.value=example.trace.source
    traceName.value=example.trace.name
    return traceChart(example.trace)
  }
  function reset(){
    if(example.numeric)return numeric.restore()
    if(example.trace)return restoreChart()
    by("Source").value=example.source
    by("Data").value=dataString(example.data)
    return check(example.source,by("Data").value,true)
  }
  async function open(){
    const desired=architectureStudies.find(s=>s.id==="architecture-"+location.hash.slice(1))??architectureStudies[0]
    if(example===desired)return
    if(example)draftMap.set(example.id,{source:by("Source").value,data:by("Data").value,
      trace:state?.trace,traceSource:traceSource.value,traceName:traceName.value})
    example=desired
    numeric.enter(example)
    by("Trace").hidden=!example.trace
    traceError()
    traceFocus.disabled=true
    study.dataset.ready="false"
    host.setAttribute("aria-busy","true")
    for(const tab of tabs){
      if(tab.dataset.arch===example.id)tab.setAttribute("aria-current","page")
      else tab.removeAttribute("aria-current")
    }
    const saved=draftMap.get(desired.id)
    if(example.numeric)return numeric.reopen()
    if(saved?.trace)await traceChart(saved.trace)
    else await reset()
    if(saved&&example===desired){
      if(example.trace){
        traceSource.value=saved.traceSource
        traceName.value=saved.traceName
      }
      by("Source").value=saved.source
      by("Data").value=saved.data
      if(!saved.trace&&(saved.source!==example.source||saved.data!==dataString(example.data)))
        await check(saved.source,saved.data)
    }
  }
  try{
    runtime=await createRuntime(wasmBytes(),{compute:"wasm"})
    addEventListener("pagehide",e=>{if(!e.persisted){stopped=true;engine?.destroy();runtime.destroy()}})
    try{
      engine=await webGPU(surface,pigments,unavailable,runtime)
      if(stopped){engine.destroy();return}
    }catch(e){unavailable(e);return}
    policy=policyInspector({by,compiler:runtime.compiler,save})
    numeric=numericInspector({by,compiler:runtime.compiler,save,select,render:async ir=>{
      const target=example,dataText=dataString(ir.data)
      if(!await check(target.source,dataText,true,null,ir)||target!==example)return false
      by("Source").value=target.source
      by("Data").value=dataText
      return true
    }})
    const definitions=runtime.compiler.library().definitions
    for(const id of ["Kernel","Percentile"])by(id).onchange=()=>{
      if(!state?.stock||!example.measurement)return
      costs()
      display()
    }
    by("SaveResults").onclick=()=>{
      if(state?.stock&&example.measurement)
        save(JSON.stringify(example.measurement,null,2)+"\n","cpu-arm64.json","application/json")
    }
    by("Library").textContent=definitions.length+" definitions · "+definitions.filter(d=>d.kind==="chart").length+" charts"
    await open()
    addEventListener("hashchange",()=>{
      if(stopped||location.hash==="#goals"||location.hash==="#architecturePlot")return
      open()
    })
    for(const link of document.querySelectorAll("[data-arch-link]"))link.onclick=()=>by("Study").scrollIntoView()
    by("Previous").onclick=()=>select(choice-1)
    by("Next").onclick=()=>select(choice+1)
    by("TraceToggle").onclick=()=>{
      const form=by("TraceForm")
      form.hidden=!form.hidden
      by("TraceToggle").setAttribute("aria-expanded",String(!form.hidden))
      by("TraceToggle").textContent=form.hidden?"Change chart":"Close source"
      if(!form.hidden)traceSource.focus()
    }
    by("TraceForm").onsubmit=event=>{
      event.preventDefault()
      void traceChart({source:traceSource.value,name:traceName.value.trim()})
    }
    by("TraceReset").onclick=restoreChart
    traceFocus.onchange=()=>moveTrace(traceFocus.value)
    by("TraceMove").onclick=async()=>{
      await moveTrace(diagram.nodes[choice].label)
      host.focus({preventScroll:true})
      host.scrollIntoView({block:"nearest"})
    }
    by("Edit").onclick=()=>{
      editor.hidden=!editor.hidden
      by("Edit").setAttribute("aria-expanded",String(!editor.hidden))
      by("Edit").textContent=editor.hidden?"View & edit .viz":"Close editor"
      if(!editor.hidden)by("Source").focus()
    }
    by("Run").onclick=()=>check(by("Source").value,by("Data").value)
    by("Reset").onclick=reset
    by("SaveSvg").onclick=()=>{
      const svg=host.querySelector("svg").cloneNode(true)
      for(const g of svg.querySelectorAll("[data-index]")){
        g.removeAttribute("role");g.removeAttribute("data-highlight");g.removeAttribute("tabindex");g.removeAttribute("aria-pressed")
      }
      svg.setAttribute("role","img")
      svg.setAttribute("aria-label",by("Title").textContent)
      save(new XMLSerializer().serializeToString(svg),state.name+".svg","image/svg+xml")
    }
    by("SaveSource").onclick=()=>save(by("Source").value,state.name+".viz","text/plain")
    by("SaveData").onclick=()=>save(by("Data").value,state.name+".json","application/json")
    new ResizeObserver(()=>{
      if(!state||Math.max(280,Math.floor(host.clientWidth))===lastWidth)return
      try{paint({...state,choice})}catch(e){error(e)}
    }).observe(host)
  }catch(e){error(e)}
})()
