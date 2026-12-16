import {createRuntime} from "./engine.js"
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
    for(const id of ["Gallery","Home"])by(id).href="./index.html"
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
  const draftMap=new Map()
  let runtime,example,state,choice,diagram,requestId=0,lastWidth=0
  const kinds={flow:"Flowchart",sankey:"Sankey",matrix:"Dependency matrix"}
  const label=(id)=>diagram.nodes[id].label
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
    names.replaceChildren()
    counts.replaceChildren()
    by("Number").textContent=(current?"Node ":"Edge ")+(current?choice+1:choice-n+1)+" / "+(current?n:edges.length)
    by("Label").textContent=selectionName(choice)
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
      by("Note").textContent=state.stock?example.notes[choice]:
        "Node "+current.id+" in the current dataset. Choose a connection to inspect its source row."
      if(diagram.kind!=="flow"){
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
      by("Note").textContent=item.feedback?"This link returns to a previous stage. A cycle is valid in a flowchart.":
        diagram.kind==="matrix"?"Each caller appears on a row. Its dependency appears in the column.":
        diagram.kind==="sankey"?"Ribbon width is proportional to this edge’s share of the flow.":
        "This arrow connects the two named stages. Select an endpoint to inspect it."
      stat(state.chart.axes[2]||"Weight",item.weight)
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
        box.setAttribute("stroke",active?orange:related?blue:box.dataset.stroke)
        box.setAttribute("stroke-width",active?3:related?2:1.25)
      }
      if(line){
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
  function select(i,focus=false){
    if(!diagram)return
    const count=diagram.nodes.length+diagram.edges.length
    choice=(i+count)%count
    display()
    if(focus)host.querySelector('[data-index="'+choice+'"]')?.focus({preventScroll:true})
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
    const {id,label,layer}=node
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
      const dark=layer===0
      const color=dark?"#fff":ink
      box(g,node.bounds,dark?blue:node.outgoing===0?"#c3eee5":"#fffefa",blue,7)
      const w=r-l-10,font=w>124?15:13
      const split=label.indexOf(" ")
      if(split>0&&label.length*font*.57>w){
        fit(g,x,y-8,label.slice(0,split),w,font,color)
        fit(g,x,y+8,label.slice(split+1),w,font,color)
      }else fit(g,x,y,label,w,font,color)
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
        vector("rect",svg,{x:left+j*size+2,y:top+i*size+2,width:size-4,height:size-4,fill:"#edf1ed",rx:3})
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
    const width=Math.max(280,Math.floor(host.clientWidth))
    const height=current.chart.kind==="matrix"?Math.max(305,Math.min(510,width*.80)):
      width<620?(current.chart.kind==="sankey"?406:example.id.endsWith("review")?512:424):
      Math.min(460,Math.max(326,Math.round(width*.41)))
    const scene=runtime.layout(current.chart,width,height)
    if(!scene.diagram)throw Error("Choose flow, sankey or matrix for this page.")
    state=current;diagram=scene.diagram;lastWidth=width
    host.replaceChildren()
    const svg=vector("svg",host,{xmlns:ns,role:"group","aria-label":example.title+
      ". Use arrow keys to select a node or connection.",viewBox:"0 0 "+width+" "+height,width,height})
    vector("title",svg,{},example.title)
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
    select(current.choice??example.start)
    const def=state.definition
    by("Kind").textContent=kinds[diagram.kind]+" · "+diagram.edges.length+" edges"
    by("Title").textContent=state.stock?example.title:state.chart.title||state.name
    by("Context").textContent=state.stock?example.context:"Private diagram · The displayed geometry comes from your last successful check."
    by("Status").textContent="Checked in Wasm · "+state.name
    by("Id").textContent=def.slice(0,10)
    by("Id").title=def
    by("Command").textContent="viz plot "+state.name+".viz "+state.name+" "+state.name+".json"
    by("File").textContent=state.name+".viz"
    by("SaveSvg").disabled=false
    by("Edit").disabled=false
    study.dataset.ready="true"
    study.dataset.study=example.id
    host.setAttribute("aria-busy","false")
  }
  async function check(source,dataText,stock=false){
    const id=++requestId
    by("Run").disabled=true
    error()
    try{
      if(source.length>65536||dataText.length>262144)throw Error("Use at most 64 KiB of source and 256 KiB of diagram data.")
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
      paint({chart,name,definition:definition.id,stock,source,dataText,choice:stock?example.start:0})
    }catch(e){
      if(id===requestId)error(e)
    }finally{if(id===requestId)by("Run").disabled=false}
  }
  const dataString=data=>'{\n  "categories": '+JSON.stringify(data.categories)+',\n  "rows": [\n    '+
    data.rows.map(row=>JSON.stringify(row)).join(",\n    ")+'\n  ]\n}\n'
  function reset(){
    by("Source").value=example.source
    by("Data").value=dataString(example.data)
    return check(example.source,by("Data").value,true)
  }
  async function open(){
    const desired=architectureStudies.find(s=>s.id==="architecture-"+location.hash.slice(1))??architectureStudies[0]
    if(example===desired)return
    if(example)draftMap.set(example.id,{source:by("Source").value,data:by("Data").value})
    example=desired
    study.dataset.ready="false"
    host.setAttribute("aria-busy","true")
    for(const tab of tabs){
      if(tab.dataset.arch===example.id)tab.setAttribute("aria-current","page")
      else tab.removeAttribute("aria-current")
    }
    const saved=draftMap.get(desired.id)
    await reset()
    if(saved&&example===desired){
      by("Source").value=saved.source
      by("Data").value=saved.data
      if(saved.source!==example.source||saved.data!==dataString(example.data))await check(saved.source,saved.data)
    }
  }
  try{
    runtime=await createRuntime(wasmBytes(),{compute:"wasm"})
    const definitions=runtime.compiler.library().definitions
    by("Library").textContent=definitions.length+" definitions · "+definitions.filter(d=>d.kind==="chart").length+" charts"
    await open()
    addEventListener("hashchange",()=>{
      if(location.hash==="#goals"||location.hash==="#architecturePlot")return
      open()
    })
    for(const link of document.querySelectorAll("[data-arch-link]"))link.onclick=()=>by("Study").scrollIntoView()
    by("Previous").onclick=()=>select(choice-1)
    by("Next").onclick=()=>select(choice+1)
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
        g.removeAttribute("role");g.removeAttribute("tabindex");g.removeAttribute("aria-pressed")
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
    addEventListener("pagehide",e=>{if(!e.persisted)runtime.destroy()})
  }catch(e){error(e)}
})()
