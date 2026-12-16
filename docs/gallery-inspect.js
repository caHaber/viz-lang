// Opening details fetches the generated catalogue. Dense Arrow generation
// loads its separate exporter only when the user starts an export.
const galleryUrl=new URL("./gallery.json",import.meta.url)

function entryMap(packet){
  if(packet?.format!=="viz-lang:gallery@1"||typeof packet.checker!=="string"||!Array.isArray(packet.examples))
    throw Error("Unknown gallery metadata format.")
  const entries=new Map()
  for(const example of packet.examples){
    if(typeof example?.id!=="string"||entries.has(example.id)||
      !Array.isArray(example.programs)||!Array.isArray(example.related)||!Array.isArray(example.library))
      throw Error("Invalid gallery entry.")
    entries.set(example.id,example)
  }
  return entries
}

function download(name,value,type){
  const file=URL.createObjectURL(new Blob([value],{type}))
  const link=document.createElement("a")
  link.href=file
  link.download=name
  link.click()
  setTimeout(()=>URL.revokeObjectURL(file),1000)
}

export function createGalleryInspector({examples,openDetails}){
  const find=id=>document.getElementById("inspect-"+id)
  const select=find("program"),save=find("save"),fields=find("fields")
  const rowCount=find("row-count"),generate=find("generate"),generateStatus=find("generate-status")
  let pending,active,metadata,denseModule,denseAttempt=0,stillMounted,exporting

  function data(){
    return pending??=fetch(galleryUrl).then(response=>{
      if(!response.ok)throw Error("Gallery metadata is unavailable.")
      return response.json()
    }).then(packet=>({checker:packet.checker,entries:entryMap(packet)}))
      .catch(error=>{pending=undefined;throw error})
  }
  function element(tag,text){
    const node=document.createElement(tag)
    node.textContent=text
    return node
  }
  function row(label,value,mono=false){
    const term=element("dt",label),description=element("dd",mono?"":value)
    if(mono)description.append(element("code",value))
    return [term,description]
  }
  function showProgram(){
    const program=active.programs[Number(select.value)]
    const meta=find("arguments")
    if(!program){
      meta.replaceChildren(...row("Source","The host implements this study. The gallery has no checked .viz definition for it."))
      find("source").hidden=save.hidden=fields.hidden=true
      return
    }
    const parameters=program.parameters??[]
    const type=ty=>typeof ty==="string"?ty:JSON.stringify(ty)
    meta.replaceChildren(...row("Definition",program.name+" · "+program.kind,true),
      ...row("Checked signature",program.name+"("+parameters.map(({name,ty})=>name+": "+type(ty)).join(", ")+")",true),
      ...(program.mark?row("Mark",program.mark):[]),
      ...(program.units?.some(Boolean)?row("Axis units",program.units.flatMap((unit,i)=>unit?[("XYZ"[i]??String(i+1))+" "+unit]:[]).join(" · ")):[]),
      ...(program.missing?row("Missing values",program.missing):[]),
      ...row("Semantic ID",program.id,true))
    const source=find("source")
    source.hidden=save.hidden=!program.source
    source.textContent=program.source??""
    source.scrollTop=source.scrollLeft=0
    const descriptors=program.fields??[]
    fields.hidden=!descriptors.length
    fields.open=false
    find("field-list").replaceChildren(...descriptors.flatMap(({id,hash,label,control})=>
      row(label,id+" · "+control+" · "+hash,true)))
  }
  select.onchange=showProgram
  save.onclick=()=>{
    const program=active?.programs[Number(select.value)]
    if(program?.source)download(program.name.replace(/[^A-Za-z0-9_-]/g,"_")+".viz",program.source,"text/plain")
  }
  find("json").onclick=()=>{
    if(!active)return
    const record={format:"viz-lang:gallery-example@1",checker:metadata.checker,example:active}
    download(active.id.replace(/[^A-Za-z0-9_-]/g,"_")+".json",JSON.stringify(record,null,2)+"\n","application/json")
  }

  function denseRows(example){
    const input=example.input
    if(input?.kind!=="dense"||!/^[a-z][a-z0-9_]*$/.test(input.generator)||!Array.isArray(input.sizes))return []
    return [...new Set(input.sizes.filter(value=>Number.isSafeInteger(value)&&value>0))]
  }
  function showInput(input){
    const storage={dense:"Generated Arrow IPC",typed:"Arrow IPC",rows:"JSON",comparison:"Paired JSON tables"}[input?.kind]
    const count=value=>Number.isSafeInteger(value)&&value>=0?value.toLocaleString("en-US"):""
    const columns=Array.isArray(input?.columns)?input.columns.filter(name=>typeof name==="string"):[]
    const units=columns.flatMap(name=>{
      const unit=input.fields?.[name]?.unit
      return typeof unit==="string"&&unit?[name+" "+unit]:[]
    })
    const rows=Array.isArray(input?.rows)&&input.rows.length===2&&input.rows.every(value=>count(value))
      ?count(input.rows[0])+" left · "+count(input.rows[1])+" right":count(input?.rows)
    const detail=[]
    if(storage){
      const precision={f32:"Float32 (f32)",f64:"Float64 (f64)",i32:"Int32 (i32)",i64:"Int64 (i64)"}[input.precision]
      detail.push(...row("Storage",precision?storage+" · "+precision:storage))
      if(rows)detail.push(...row(input.kind==="dense"?"Default rows":"Source rows",rows))
      if(columns.length)detail.push(...row("Input columns",columns.join(", "),true))
      if(units.length)detail.push(...row("Field units",units.join(" · ")))
      const sampling=input.sampling
      const budget=count(sampling?.budget)
      if(sampling?.algorithm==="minmax"&&budget){
        const retainsBand=Array.isArray(sampling.extrema)&&sampling.extrema.includes("min_lower")&&sampling.extrema.includes("max_upper")
        detail.push(...row("Reference sampling","Min/max envelope · up to "+budget+" slots"+
          (retainsBand?" for the line and uncertainty band":"")))
      }
    }
    const list=find("input-meta"),recipe=find("input-recipe")
    list.replaceChildren(...detail)
    list.hidden=!detail.length
    recipe.open=false
    recipe.hidden=typeof input?.recipe!=="string"||!input.recipe.trim()
    find("recipe-text").textContent=recipe.hidden?"":input.recipe
    return detail.length>0||!recipe.hidden
  }
  generate.onclick=async()=>{
    const example=active,current=stillMounted,rows=Number(rowCount.value)
    if(!current?.()||generate.disabled||!denseRows(example).includes(rows))return
    const controller=new AbortController()
    exporting=controller
    const valid=()=>active===example&&current()&&!controller.signal.aborted
    generate.disabled=rowCount.disabled=true
    generateStatus.dataset.error="false"
    generateStatus.textContent="Loading Arrow exporter…"
    find("generated-command").hidden=true
    try{
      if(!denseModule){
        denseModule=(denseAttempt?import("./gallery-dense.js?retry="+denseAttempt):import("./gallery-dense.js"))
          .catch(error=>{denseModule=undefined;denseAttempt++;throw error})
      }
      const {exportDenseExample}=await denseModule
      if(!valid())return
      const count=rows.toLocaleString("en-US")
      generateStatus.textContent="Generating "+count+" rows…"
      const bytes=await exportDenseExample(example,rows,{signal:controller.signal})
      if(!valid())return
      if(!(bytes instanceof Uint8Array)||!bytes.length)throw Error("The exporter returned no Arrow data.")
      const name=example.input.generator
      download(name+".arrows",bytes,"application/vnd.apache.arrow.stream")
      generateStatus.textContent=count+" rows prepared · "+bytes.byteLength.toLocaleString("en-US")+" B."
      find("generated-command").textContent="viz plan "+name+".viz "+name+" "+name+".arrows"
      find("generated-command").hidden=false
    }catch(error){
      if(valid()){
        generateStatus.dataset.error="true"
        generateStatus.textContent="Arrow generation failed. "+(error?.message??"Try again.")
      }
    }finally{
      if(exporting===controller)exporting=undefined
      if(valid())generate.disabled=rowCount.disabled=false
    }
  }
  function cancel(){
    exporting?.abort()
    exporting=undefined
  }
  function render(example,isCurrent){
    active=example
    stillMounted=isCurrent
    find("title").textContent=example.title
    find("category").textContent=example.category
    find("description").textContent=example.description
    find("context").textContent=example.context
    find("context").hidden=!example.context
    find("open").href=examples.get(example.id).href
    select.replaceChildren(...example.programs.map((program,i)=>new Option(program.name,i)))
    find("program-choice").hidden=example.programs.length<2
    select.value="0"
    showProgram()
    const assets=(example.assets??[]).flatMap(asset=>{
      // Downloadable source material is shipped alongside the generated gallery.
      if(!/^\.\/gallery-data\/[A-Za-z0-9_-][A-Za-z0-9_.-]*$/.test(asset.href)||
        !Number.isSafeInteger(asset.bytes)||asset.bytes<0||!/^[0-9a-f]{64}$/.test(asset.sha256))return []
      const link=element("a",asset.label)
      const url=new URL(asset.href,galleryUrl)
      link.href=url
      link.download=url.pathname.split("/").at(-1)
      const row=document.createElement("li")
      row.append(link,element("small",asset.bytes.toLocaleString("en-US")+" B · SHA-256 "+asset.sha256))
      return [row]
    })
    find("assets").replaceChildren(...assets)
    find("assets").hidden=!assets.length
    const sizes=denseRows(example)
    const described=showInput(example.input)
    find("data").hidden=!assets.length&&!sizes.length&&!described
    find("dense").hidden=!sizes.length
    rowCount.replaceChildren(...sizes.map(size=>new Option(size.toLocaleString("en-US"),size)))
    if(sizes.length)rowCount.value=String(sizes.includes(example.input.rows)?example.input.rows:sizes[0])
    rowCount.disabled=generate.disabled=false
    generateStatus.textContent=""
    generateStatus.dataset.error="false"
    find("generated-command").hidden=true
    find("native").hidden=!example.command
    find("command").textContent=example.command??""
    const density=example.projection_density
    find("density").hidden=!density
    if(density){
      const url=new URL(examples.get(example.id).href)
      url.searchParams.set("density",density.cell.join(","))
      find("density-open").href=url.href
      find("density-summary").textContent="WebGPU groups the projection into "+density.side+" × "+density.side+
        " cells. Open cell ("+density.cell.join(", ")+") and choose Brush cell to isolate those points across the linked plots. "+
        "The map stays on the GPU in "+density.bytes.toLocaleString("en-US")+" bytes. Inspect cell reads "+density.cellInspectionBytes+" bytes."
      find("density-replay").textContent=example.input?.kind==="dense"?
        "For a native replay, save the chart and generate the "+example.input.rows.toLocaleString("en-US")+"-row Arrow stream above.":
        "For a native replay, save the streamed_ridge chart and its Arrow stream."
      find("density-command").textContent=density.command
      const line=example.density_line
      find("line").hidden=!line||!["row","column"].includes(line.direction)
      if(!find("line").hidden){
        const column=line.direction==="column",fixed=density.cell[column?0:1]
        url.searchParams.set("line",line.direction)
        find("line-open").href=url.href
        find("line-open").textContent="Plot "+line.direction+" "+fixed
        find("line-summary").textContent="See the share selected in each occupied cell. Start with the "+
          (column?"lower":"left")+" half brushed. Move the line with a four-byte update and keep the same density map."
        find("line-command").textContent=line.command
        const other=line.comparison
        url.searchParams.set("compareLine",other.direction+","+other.index)
        find("pair-open").href=url.href
        find("pair-open").textContent="Compare "+line.direction+" "+fixed+" with "+other.direction+" "+other.index
        find("pair-command").textContent=other.command
        url.searchParams.set("line","histogram")
        find("mixed-open").href=url.href
        find("mixed-open").textContent="Compare histogram with "+other.direction+" "+other.index
        find("mixed-command").textContent=line.mixed.command
      }
    }
    const fraction=example.histogram_chart
    const fractionBin=Number.isInteger(fraction?.bin)&&fraction.bin>=0&&fraction.bin<fraction.bins
    find("fraction").hidden=!fractionBin
    if(fractionBin){
      const url=new URL(examples.get(example.id).href)
      url.searchParams.set("fraction",fraction.bin)
      find("fraction-open").href=url.href
      find("fraction-summary").textContent="The left half of the normalized projection supplies the selected counts for "+
        fraction.bins+" histogram bins. The second checked chart opens at bin "+fraction.bin+
        " with zero automatic readback. "+fraction.empty_bin_policy
      find("fraction-replay").textContent=fraction.asset.kind==="dense"?
        "Save the chart and generate the "+fraction.producerRows.toLocaleString("en-US")+"-row Arrow stream for the native replay.":
        "Save the streamed ridge chart and the supplied Arrow stream for the native replay."
      find("fraction-command").textContent=fraction.command
    }
    const grid=example.source_grid
    find("grid").hidden=!grid
    if(grid){
      const url=new URL(examples.get(example.id).href)
      url.searchParams.set("study","source-row")
      find("grid-open").href=url.href
      find("grid-summary").textContent="Trace ordinal "+grid.source_ordinal+" through the "+grid.columns+" × "+grid.rows+
        " grid. Exclude it and bring it back with the elevation filter. WebGPU draws the marker. The native command reads one four-byte index."
      find("grid-command").textContent=grid.command
    }
    const replay=example.contour
    find("contour").hidden=!replay
    if(replay){
      const {axis,index,level}=replay.request
      const url=new URL(examples.get(example.id).href)
      url.searchParams.set("view",JSON.stringify(replay.view))
      find("contour-open").href=url.href
      find("contour-summary").textContent="XYZ"[axis]+" slice "+index+" at "+replay.coordinate+" "+replay.spatial_units+
        " · Level "+level+" "+replay.value_units+" · "+replay.segments+" segments. Download the contour request above to replay this slice."
      find("contour-command").textContent=replay.command
    }
    const surface=example.surface
    find("surface").hidden=!surface
    if(surface){
      const {request,value_units}=surface
      find("surface-summary").textContent="Level "+request.view.threshold+" "+value_units+
        " · Native frame "+request.viewport.join(" × ")+" px. The surface mesh uses WebGPU. The slice traces the same level with checked Wasm coordinates. Download the checked frame request above to replay the native view."
    }
    const library=example.library.map(name=>{
      const link=element("a",name),url=new URL(location.href)
      url.hash="#library"
      url.searchParams.delete("example")
      url.searchParams.set("def",name)
      link.href=url
      return link
    })
    find("library").replaceChildren(...library)
    find("library-section").hidden=!library.length
    const related=example.related.flatMap(id=>{
      const match=metadata.entries.get(id)
      if(!match||!examples.has(id))return []
      const button=element("button",match.title)
      button.type="button"
      button.onclick=()=>openDetails(id)
      return [button]
    })
    find("related").replaceChildren(...related)
    find("related-section").hidden=!related.length
    find("status").textContent=""
    find("body").hidden=false
  }
  async function open(id,isCurrent){
    metadata=await data()
    if(!isCurrent())return
    const example=metadata.entries.get(id)
    if(!example)throw Error("Example metadata is missing.")
    render(example,isCurrent)
  }
  return {open,cancel}
}
