// Machine-readable public examples. Resolve the same Studio factories as the
// standalone page and the same Rust checker used by its interactive editor.
import {decodeVolume,volumeContourPlane,volumeContourReplay,volumeSurfaceDefaults} from "./web/volume-data.js"
import {prepareTideInterval} from "./web/tide-interval.js"
import {generatedArrowOptions} from "./web/dense.js"
import {createHash} from "node:crypto"
import {readFileSync,writeFileSync,mkdirSync} from "node:fs"

const read=file=>readFileSync(file,"utf8")
const plain=s=>s.replace(/<[^>]*>/g,"").replaceAll("&amp;","&").replaceAll("&lt;","<").replaceAll("&gt;",">").trim()
const digest=bytes=>createHash("sha256").update(bytes).digest("hex")
const pageNames={gauges:"Gauges",buoys:"Buoys",motion:"Motion",architecture:"Architecture",proof:"Proved-GPU",flow:"Flow",stream:"Stream",volume:"Volume",instruments:"Instruments",atlas:"Atlas",studio:"Studio",signal:"Signal"}
function cards(html){
  const options=html.match(/<select id="gallery-action">([\s\S]*?)<\/select>/)?.[1]
  if(!options)throw Error("Missing gallery interaction filter")
  const offered=new Set(Array.from(options.matchAll(/<option value="([a-z-]+)">/g),m=>m[1]))
  const listed=new Set()
  const pattern=/<a class="(?:hero|tile|chart-link)" href="([^"]+)" data-example="([a-z_0-9-]+)"([^>]*)>([\s\S]*?)<\/a>/g
  const found=Array.from(html.matchAll(pattern),([,route,id,attrs,contents])=>{
    const actions=attrs.match(/\sdata-actions="([^"]+)"/)?.[1].trim().split(/\s+/)??[]
    if(actions.length!==new Set(actions).size)throw Error("Repeated gallery interaction: "+id)
    for(const action of actions){
      if(!offered.has(action))throw Error("Unknown gallery interaction: "+id+" / "+action)
      listed.add(action)
    }
    if(id!==route.slice(1).replace("#","-"))throw Error("Mismatched example ID: "+id)
    const [page,hash]=route.slice(1).split("#")
    if(!pageNames[page])throw Error("Unknown gallery destination: "+page)
    const offline="./viz-lang-"+pageNames[page]+".html"+(hash?"#"+hash:"")
    const title=plain(contents.match(/<h[23]>([\s\S]*?)<\/h[23]>/)[1])
    const description=Array.from(contents.matchAll(/<p>([\s\S]*?)<\/p>/g),m=>plain(m[1])).join(" ")
    const category=plain(contents.match(/<small>([\s\S]*?)<\/small>/)[1])
    const preview="."+contents.match(/<img src="(\/preview\/[a-z_0-9-]+\.webp)"/)[1]
    if(!description||!title||!category)throw Error("Incomplete example: "+id)
    return {id,route,offline,title,description,category,preview,actions}
  })
  for(const name of offered)if(!listed.has(name))throw Error("No examples for "+name)
  if(!found.length||found.length!==html.match(/<a class="(?:hero|tile|chart-link)"/g)?.length||
     new Set(found.map(card=>card.id)).size!==found.length)throw Error("Missing or repeated gallery ID")
  return found
}

// Consecutive entries are alternatives that share a dataset, an interaction
// or a visual question. Neighbours work both ways, even across standalone apps.
const sequences=[
  "studio-braid studio-spiral stream studio-surface studio-interference studio-scatter studio-braid",
  "studio-braid stream studio-std_heatmap",
  "stream studio-std_brush_fraction studio-braid",
  "studio-spiral studio-std_brush_fraction studio-std_histogram",
  "studio-normalize studio-ridge_east studio-ridge_north stream studio-ridge_east",
  "studio-ridge_north studio-plume_profile",
  "studio-compare studio-iris_scores studio-petals studio-flowers studio-iris_row studio-iris_summary studio-means studio-compare",
  "studio-compare studio-station_shift studio-faceted_bands studio-tide_watch studio-envelope studio-profile studio-std_profile",
  "studio-summary studio-mean_error studio-std_interval studio-std_histogram studio-lengths studio-percentiles studio-quartiles studio-extrema studio-summary",
  "studio-field studio-std_heatmap studio-terrain studio-normalize studio-surface",
  "studio-std_area studio-area_plot studio-calibration studio-profile studio-std_profile studio-std_area",
  "studio-std_bars studio-means studio-shares studio-std_proportions studio-std_bars",
  "studio-multiplication studio-std_columns studio-std_cloud studio-flowers",
  "studio-polar studio-std_polar studio-spiral",
  "studio-trajectory studio-coil studio-std_path studio-braid studio-trajectory",
  "studio-normalize stream flow flow-cell volume-strata volume flow",
  "volume studio-plume_profile studio-shelf_profile volume-strata",
  "volume volume-plume-surface volume-strata-surface volume-strata",
  "flow studio-flow_speed flow-cell",
  "studio-profile signal studio-tide_watch",
  "studio-tide_watch studio-tide_window motion",
  "studio-tide_watch gauges studio-tide_window",
  "motion gauges buoys",
  "studio-std_flow_map architecture architecture-review studio-fixture_station",
  "architecture-review architecture-dependencies studio-std_dependency_matrix",
  "architecture architecture-population studio-std_row_flow stream",
  "architecture-dependencies architecture studio-normalize",
  "architecture-trace architecture stream studio-std_flow_map",
  "architecture-targets architecture architecture-trace architecture-dependencies",
  "architecture-trace architecture-ir architecture-targets",
  "studio-std_flow_map studio-std_row_flow studio-std_dependency_matrix",
  "atlas-local atlas-match atlas",
  "atlas-local atlas atlas-moon studio-lunar_features studio-apollo_sites atlas-moon",
  "atlas atlas-placement instruments studio-coastal_speed studio-basin_path instruments-basin instruments",
  "instruments motion studio-coastal_height studio-coastal_airspeed motion studio-coastal_speed",
  "motion buoys signal",
  "buoys studio-compare",
  "atlas-placement instruments-basin studio-basin_path studio-orbit_path",
  "atlas-moon atlas-orbit studio-lunar_range studio-orbit_depth studio-orbit_path atlas-launch studio-altitude atlas-launch atlas-orbit",
  "studio-latency studio-latency_classes proof studio-iris_summary",
  "studio-station_shift studio-fixture_station proof",
]
const irisNames=new Set("iris_scores mean_error extrema summary means petals lengths shares flowers quartiles percentiles compare iris_row iris_summary".split(" "))
const realData="Fisher’s Iris · UCI Machine Learning Repository · CC BY 4.0."
const flightCommand=name=>"viz flight-plan "+name+".json "+name+"-request.json"
const sources={
  signal:"Synthetic reference and delayed voltage traces in mV on a shared 100 ms clock. Correlations omit unobserved pairs. Positive delays mean the recording is later.",
  atlas:"NASA Blue Marble and Natural Earth land boundaries. WGS 84 longitude and latitude in degrees on a 6,371 km display sphere.",
  "atlas-match":"Synthetic observation and reference sites in OGC:CRS84. The nearest-neighbour calculation uses longitude and latitude in degrees and a 6,371,008.8 m sphere.",
  "atlas-local":"Synthetic Pacific training points in GeoJSON CRS84. Longitude precedes latitude. Local files stay in the browser.",
  "atlas-placement":"A fictional aircraft placement on the Earth display sphere. Model distances are in metres. Size is exaggerated 10,000 times.",
  "atlas-moon":"Fifteen USGS features in IAU/LOLA 2011 and six NASA landing positions in Mean Earth/Polar Axis DE421. Atlas displays the layers in their declared frames.",
  "atlas-orbit":"Educational Kepler ellipse sampled from model perigee. The chart shows the same idealized distance in kilometres.",
  "atlas-launch":"Fictional nine-minute ascent to 400 km followed by a model circular orbit. The chart uses elapsed minutes and the checked ascent function.",
  stream:"Five synthetic Arrow IPC batches in local ENU. Horizontal coordinates are in kilometres. Elevation in centimetres is converted to metres for display.",
  volume:"Synthetic thermal plume. The checked scalar field supplies a 64 × 56 × 64 texture. The slice and WebGPU views share the same samples.",
  "volume-strata":"Synthetic shelf thermocline with a 20 × 14 × 12 scalar grid and explicit coordinate units.",
  "volume-plume-surface":"Synthetic temperature anomalies in kelvin on the bundled 64 × 56 × 64 plume grid. The WebGPU mesh and CPU slice use the same level and samples.",
  "volume-strata-surface":"Synthetic temperatures in °C on a 20 × 14 × 12 shelf grid. Sample spacing and positions are in metres in a local Cartesian Z-up frame.",
  flow:"Synthetic oscillating double gyre on a 2 m by 1 m plane. Velocity is in metres per second. Time is in seconds.",
  "flow-cell":"Synthetic steady circulation cell on the same 2 m by 1 m plane, with a separate pair of velocity kernels.",
  proof:"Synthetic service latency in milliseconds. This portable example includes a native proof receipt for its integer cap.",
}

export async function writeGallery(runtime,studioModules,output,fixtureLesson,architecture,review){
  // The modules are trusted repository build inputs, before HTML wrapping.
  const code=studioModules.join("\n")+"\nexport {samples,studioCatalogue,denseExamples,standardExamples,projectExamples,stationDemo,comparisonDemo}"
  const data=await import("data:text/javascript;base64,"+Buffer.from(code).toString("base64"))
  const {compiler}=runtime
  const library=compiler.library().definitions
  const standard=new Map(library.map(d=>[d.id,d]))
  const advance=library.find(d=>d.module==="flow"&&d.name==="flow_advance_axis")
  const entries=cards(read("viz/web/examples.html"))
  const examples=new Map(entries.map(e=>[e.id,e]))
  for(const example of entries)Object.assign(example,{related:[],library:[],programs:[],assets:[]})
  for(const line of sequences){
    const ids=line.split(" ")
    for(let i=1;i<ids.length;i++){
      const pair=ids.slice(i-1,i+1)
      for(const id of pair){
        const card=examples.get(id)
        if(!card)throw Error("Unknown related example: "+id)
        const other=pair.find(o=>o!==id)
        if(other&&!card.related.includes(other))card.related.push(other)
      }
    }
  }
  let checker
  const seen=new Map()
  mkdirSync(output+"/gallery-data",{recursive:true})
  function asset(e,label,file,bytes){
    if(!/^[a-z0-9_-]+\.(?:json|geojson|glb|arrows|viz)$/.test(file))throw Error("Bad public asset name: "+file)
    const sha256=digest(bytes)
    const existing=seen.get(file)
    if(existing&&existing!==sha256)throw Error("Conflicting public asset: "+file)
    if(!existing)writeFileSync(output+"/gallery-data/"+file,bytes)
    seen.set(file,sha256)
    e.assets.push({label,href:"./gallery-data/"+file,bytes:bytes.length,sha256})
  }
  function fixture(e,label,path){
    asset(e,label,path.split("/").at(-1),readFileSync(path))
  }
  function json(e,label,file,value){
    asset(e,label,file+".json",Buffer.from(JSON.stringify(value)+"\n"))
  }
  function link(e,id){
    const def=standard.get(id)
    if(!def)return
    const key=def.module+"::"+def.name
    if(e.library.includes(key))return
    e.library.push(key)
    for(const called of def.calls)link(e,library.find(d=>d.name===called).id)
  }
  function program(e,input,name){
    const checked=compiler.check(input)
    const definitions=Object.entries(checked.definitions)
    if(!name){
      const charts=definitions.filter(([,d])=>d.kind==="chart")
      if(charts.length!==1)throw Error("Specify a chart for "+e.id)
      name=charts[0][0]
    }
    const fact=checked.definitions[name]
    if(!fact)throw Error("Unknown definition "+name+" in "+e.id)
    const source=compiler.closure(input,name).source
    const verified=compiler.check(source)
    checker??=verified.checker
    if(verified.checker!==checker||verified.definitions[name]?.id!==fact.id)throw Error("Changed example closure "+name)
    for(const d of Object.values(verified.definitions))link(e,d.id)
    const fields=compiler.fields(source,name).map(({id,hash,label,control})=>({id,hash,label,control}))
    const parameters=fact.parameters.map(({name,ty})=>({name,ty:({F64:"f64",I64:"i64",Bool:"bool"})[ty]??ty}))
    const result={name,id:fact.id,kind:fact.kind,source,parameters,fields}
    if(fact.kind==="chart"){
      const {nodes,dependency_groups:groups}=compiler.graph(source,name)
      result.mark=nodes["presentation/kind"].metadata
      result.missing=nodes.missing.metadata.policy
      const units=nodes["presentation/units"]?.metadata.units
      if(units)result.units=units
      result.dependencies={}
      for(const [key,group] of Object.entries(groups)){
        result.dependencies[key]={key:group.key,definitions:group.definitions}
        for(const id of Object.values(group.definitions))link(e,id)
      }
    }
    e.programs.push(result)
    return result
  }
  function card(id){
    const e=examples.get(id)
    if(!e)throw Error("Missing gallery destination: "+id)
    return e
  }
  const studioSample=name=>card("studio-"+name)
  const stock=[...data.denseExamples(data.studioCatalogue),...data.standardExamples(data.studioCatalogue)]
  for(const sample of [...stock,...data.samples,...data.projectExamples(runtime)]){
    const e=studioSample(sample.name)
    const p=program(e,sample.source,sample.definition?.name)
    if(sample.definition&&sample.definition.id!==p.id)throw Error("Different standard definition in "+e.id)
    e.context=sample.info
    if(["area_plot","profile","trajectory","field","coil","multiplication","polar","scatter"].includes(sample.name)&&
       !/synthetic/i.test(e.context))e.context="Synthetic data. "+e.context
    if(irisNames.has(sample.name)&&!e.context.includes("CC BY"))e.context=realData+" "+e.context
    if(sample.dense){
      e.input={kind:"dense",generator:sample.name,rows:sample.dense,precision:"f32",columns:p.parameters.map(x=>x.name),sizes:[65536,262144,1048576]}
      e.command="viz graph "+p.name+".viz "+p.name
    }else if(sample.typed){
      const {values,columns,recipe,fields}=sample.typed()
      const table=runtime.table(columns,values)
      try{
        const bytes=runtime.exportArrow(table,generatedArrowOptions(sample.name,p.id,recipe,fields))
        const sampling=compiler.graph(p.source,p.name).nodes.sampling?.metadata
        e.input={kind:"typed",rows:table.rows,columns,precision:"f32",recipe,fields,sampling}
        asset(e,"Samples · Arrow IPC",sample.name+".arrows",bytes)
        if(sample.name==="tide_watch"){
          const handle=await prepareTideInterval({values,columns,fields},{publicView:true})
          const chart=await runtime.prepareTable(p.source,p.name,table)
          const display=handle.display(chart.execution.sampling)
          e.tide_interval=JSON.parse(display.encode(display.initialSpan()))
        }
        if(sample.name==="envelope"){
          const inputs={}
          for(const side of ["before","after"]){
            const {name,ipc,data_id}=review[side]
            const data=Buffer.from(ipc,"base64")
            if(data_id!==digest(data))throw Error("Unpinned Arrow review sample")
            asset(e,"Buoy review · "+side,name,data)
            inputs[side]={ipc,data_id}
          }
          const {columns,rows,cells}=compiler.reviewArrow(inputs.before,inputs.after)
          e.arrow_review={description:review.description,columns,rows,cells}
        }
        e.command="viz plot "+p.name+".viz "+p.name+" "+sample.name+".arrows"
      }finally{table.destroy()}
    }else{
      const {rows,categories}=sample
      const table=categories?.length?{rows,categories}:rows
      const name=sample.name!=="shares"&&irisNames.has(sample.name)&&rows[0]?.species?"iris":sample.name
      json(e,"Chart data · JSON",name,table)
      e.input={kind:"rows",rows:rows.length}
      e.command="viz plot "+p.name+".viz "+p.name+" "+name+".json"
      if(sample.flow){
        const track=sample.flow.defaultProfile()
        if(track.definition!==p.id||track.chart!==p.name)throw Error("Profile does not match "+p.name)
        json(e,"Particle request · JSON",p.name+"-request",track.request)
        if(track.advance_id!==advance.id)throw Error("Unexpected Flow trajectory helper")
        e.input.profile={field:track.field_id,seed:track.seed_sha256,steps:track.steps,
          advance:track.advance_id,identity:track.identity}
        link(e,track.advance_id)
        e.command="viz flow-profile "+p.name+"-request.json"
        for(const name of track.components)link(e,library.find(d=>d.name===name).id)
      }
      if(sample.ridge){
        const cut=sample.ridge.defaultProfile()
        if(cut.definition!==p.id||cut.chart!==p.name||cut.selected.ordinal!==101)
          throw Error("Source transect does not match "+p.name)
        json(e,"Transect request · JSON",p.name+"-request",cut.request)
        fixture(e,"Source grid · Arrow IPC","arrow/fixtures/normalized.arrows")
        if(e.assets.at(-1).sha256!==cut.arrow_sha256)throw Error("Ridge input changed")
        e.input.profile={grid:cut.grid,axis:cut.axis,ordinal:cut.ordinal,identity:cut.identity,
          ipc_sha256:cut.arrow_sha256,selected_row:cut.selected_row,units:cut.units,frame:"local-enu"}
        e.command="viz ridge-profile "+p.name+"-request.json"
      }
      if(sample.volume){
        const cut=sample.volume.defaultProfile()
        if(cut.definition!==p.id||cut.chart!==p.name)throw Error("Profile does not match "+p.name)
        json(e,"Column request · JSON",p.name+"-request",cut.request)
        e.input.profile={grid:cut.grid,axis:cut.axis,voxel:cut.voxel,identity:cut.identity}
        e.command="viz volume-profile "+cut.scene+" "+p.name+"-request.json"
        if(cut.field_id)link(e,cut.field_id)
      }
    }
  }
  for(const [name,demo] of [["compare",data.comparisonDemo()],["station_shift",data.stationDemo()]]){
    const e=studioSample(name)
    const spec=demo.spec??JSON.parse(demo.fixture_json).spec
    for(const side of [spec.left,spec.right])program(e,demo.source,side.chart)
    e.context=demo.provenance
    json(e,"Comparison · JSON",name,spec)
    e.input={kind:"comparison",rows:[spec.left.rows.length,spec.right.rows.length]}
    const path=demo.spec?"viz/examples/paired.viz":"examples/statistics/multiview.viz"
    fixture(e,"Both charts · .viz",path)
    e.command="viz compare "+path.split("/").at(-1)+" "+name+".json"
  }
  for(const [id,context] of Object.entries(sources))card(id).context=context
  for(const [id,which] of [["instruments","coastal"],["instruments-basin","basin"]]){
    const e=card(id)
    const sample=studioSample(which==="coastal"?"coastal_speed":"basin_path")
    const path="viz/examples/aircraft/"+which+".json"
    const flight=JSON.parse(read(path))
    e.context=flight.provenance.source+" · "+flight.provenance.license+" · "+flight.frame.origin+". Position in metres. Elapsed time in seconds. The linked chart uses the same authored records."
    for(const target of [e,sample]){
      target.command=flightCommand(which)
      fixture(target,"Original flight · JSON",path)
      const spec=readFileSync("examples/flight/"+which+".json")
      asset(target,"Replay request · JSON",which+"-request.json",spec)
    }
    program(e,sample.programs[0].source)
    fixture(e,"Aircraft model · GLB","viz/examples/aircraft/research_aircraft.glb")
  }
  {
    const e=card("motion")
    e.context="Synthetic coastal flight · CC0. Each observation pairs height above a fictional east, north, up origin (m) and true airspeed (m/s) by elapsed seconds."
    const source=read("viz/examples/flight-notes.viz")
    const rows=[]
    for(const name of ["coastal_height","coastal_airspeed"]){
      const sample=studioSample(name)
      const p=program(e,source,name)
      if(sample.programs[0].id!==p.id)throw Error("Mismatched flight chart "+name)
      e.assets.push({...sample.assets[0],label:p.name+" · JSON"})
      rows.push(sample.input.rows)
      e.command??=sample.command
    }
    if(rows[0]!==rows[1])throw Error("Flight charts have different observation counts")
    e.input={kind:"rows",rows:rows[0]}
    fixture(e,"Both charts · .viz","viz/examples/flight-notes.viz")
    fixture(e,"Original flight · JSON","viz/examples/aircraft/coastal.json")
  }
  {
    const e=card("buoys")
    const inputPath="viz/examples/buoys.json",sourcePath="viz/examples/buoys.viz"
    const source=read(sourcePath)
    const p=program(e,source,"buoy_watch")
    const study=JSON.parse(read(inputPath))
    if(study.format!=="viz-buoy-watch@1"||study.snapshots.length!==4)
      throw Error("Unexpected Buoy Watch replay format")
    const stationKeys=new Set(study.stations.map(station=>station.key))
    fixture(e,"Four UTC snapshots · JSON",inputPath)
    fixture(e,"Original chart · .viz",sourcePath)
    const snapshots=study.snapshots.map(({time,rows})=>{
      if(!/^(?:[01]\d|2[0-3]):[0-5]\d$/.test(time))throw Error("Invalid buoy snapshot time")
      const chart=runtime.bind(p.source,p.name,rows)
      const keys=chart.selection_keys
      if(chart.interaction?.key!=="station"||keys?.column!=="station"||keys.kind!=="string"||
         keys.values.length!==rows.length||rows.some(([key],i)=>!stationKeys.has(key)||keys.values[i]!==key))
        throw Error("The checked buoy input lost a station key at "+time)
      const file="buoy-watch-"+time.replace(":","")
      json(e,time+" UTC · Chart rows",file,rows)
      return {time,rows:rows.length,asset:e.assets.at(-1).href}
    })
    e.context=study.provenance+" Surface temperature in °C and dissolved oxygen in mg/L. Station IDs are exact strings."
    e.input={kind:"rows",rows:snapshots[0].rows,columns:["station","temperature","oxygen"],
      fields:{temperature:{unit:"°C"},oxygen:{unit:"mg/L"}},snapshots,
      recipe:"Four synthetic UTC snapshots of the same buoy network. Each chart rows file replays one snapshot."}
    e.command="viz plot "+p.name+".viz "+p.name+" "+snapshots[0].asset.split("/").at(-1)
  }
  {
    const e=card("gauges")
    const inputPath="viz/examples/gauges.json",sourcePath="viz/examples/gauges.viz"
    const source=read(sourcePath)
    const request=JSON.parse(read(inputPath))
    const checked=runtime.alignTime(source,request)
    if(checked.format!=="viz-time-alignment@1"||checked.column!=="minute"||
       checked.unit!=="min"||checked.interval?.length!==2||checked.interval[0]!==20||checked.interval[1]!==60)
      throw Error("Unexpected Gauges alignment window")
    const sides=["left","right"]
    for(const [side,name] of [["left","jetty"],["right","lagoon"]]){
      const p=program(e,source,name)
      if(request[side].chart!==name||checked[side].chart!==name||
         checked[side].definition_id!==p.id||checked[side].value_unit!=="m")
        throw Error("Mismatched checked Gauges series "+name)
    }
    const describe=({chart,rows,clock,budget})=>({chart,rows:rows.length,clock,budget})
    e.context="Synthetic jetty and lagoon observations of the Tide Watch water level. Independent sampling schedules share a declared clock in minutes since 06:30. Gaps break observed support."
    e.input={kind:"time-alignment",rows:sides.map(side=>request[side].rows.length),
      interval:checked.interval,left:describe(request.left),right:describe(request.right),
      columns:["minute","level"],fields:{minute:{unit:"min"},level:{unit:"m"}},
      recipe:"Independent gauge schedules. The checked interval compares observed time support without joining or filling the missing readings."}
    fixture(e,"Both checked gauge charts · .viz",sourcePath)
    fixture(e,"Source observations and alignment request · JSON",inputPath)
    e.command="viz align-time gauges.viz gauges.json"
  }
  const {packet,fixture_sha256,description,choices}=fixtureLesson
  const station=studioSample(fixtureLesson.name)
  const plot=program(station,packet.source,packet.name)
  if(plot.id!==packet.id||packet.checker!==checker)throw Error("Mismatched station lesson")
  const [,stationRows]=JSON.parse(packet.json)
  station.context=description
  station.input={kind:"rows",rows:stationRows.length}
  station.fixture={revision:packet.revision,data_id:packet.data_id,requirements:packet.rules,fixture_sha256,
    edits:choices,review:"portable subset with native requirements"}
  json(station,"Station readings · JSON","station-readings",stationRows)
  json(station,"Checked Studio snapshot · JSON","station-snapshot",packet)
  fixture(station,"Native visual fixture · JSON","examples/statistics/visual_fixture.json")
  station.command="viz plot station.viz station station-readings.json"
  for(const study of architecture){
    const e=card(study.id)
    const p=program(e,study.source,study.name)
    if(study.id==="architecture")program(e,"use std::compiler::gpu_lowering;","gpu_lowering")
    if(p.id!==study.definition||p.mark!==study.kind)throw Error("Diagram differs from checked definition "+study.id)
    const chart=await runtime.prepare(p.source,p.name,study.data.rows,study.data.categories)
    const plan=runtime.layout(chart,960,560).diagram
    if(plan?.edges.length!==study.data.rows.length)throw Error("Incomplete diagram "+study.id)
    e.context=study.context
    json(e,"Directed edges and node labels · JSON",study.id,study.data)
    e.input={kind:"rows",rows:plan.edges.length}
    e.command="viz plot "+p.name+".viz "+p.name+" "+study.id+".json"
    if(study.measurement)fixture(e,"ARM64 measurements · JSON","docs/research/cpu-arm64.json")
    if(study.numeric){
      const {name,source,root,args}=study.numeric
      const producer=program(e,source,name)
      if(producer.id!==root||JSON.stringify(compiler.irFlow(source,name))!==JSON.stringify(study.data))
        throw Error("Numeric instructions differ from "+name)
      e.numeric_flow={name,root,args}
      program(e,"use std::compiler::numeric_guard;","numeric_guard")
      program(e,"use std::compiler::numeric_class;","numeric_class")
    }
    if(study.trace){
      const {name,source,focus,root}=study.trace
      const target=program(e,source,name)
      if(target.id!==root||JSON.stringify(compiler.graphFlow(target.source,name,focus))!==JSON.stringify(study.data))
        throw Error("Diagram dependencies differ from "+name)
      e.graph_focus={name,root,focus}
    }
  }
  const stream=card("stream")
  const ridge=read("viz/examples/stream-lab.viz")
  for(const name of ["streamed_ridge","ridge_reference"])program(stream,ridge,name)
  link(stream,library.find(d=>d.name==="linked_unit_disk_q10").id)
  fixture(stream,"Stream · Arrow IPC","arrow/fixtures/normalized.arrows")
  stream.command="viz plan streamed_ridge.viz streamed_ridge normalized.arrows"
  stream.source_grid={columns:49,rows:49,source_ordinal:101,focus_upload_bytes:4,source_inspection_bytes:4,
    retained_point_bytes:16,automatic_readback_bytes:0,
    command:"viz stream-review streamed_ridge.viz streamed_ridge normalized.arrows 2401 --box -3 -3 0.35 3 3 1.10 --source-grid 49 --focus-row 101 --source-row 101",
    route:"/stream?study=source-row",offline:"./viz-lang-Stream.html?study=source-row"}
  const proof=card("proof")
  program(proof,read("examples/statistics/latency.viz"),"latency")
  fixture(proof,"Latency · Arrow IPC","arrow/fixtures/latency.arrows")
  proof.command="viz plot latency.viz latency latency.arrows"
  {
    const e=card("signal")
    const samples=JSON.parse(read("viz/examples/signal/delayed.json"))
    const request=JSON.parse(read("viz/examples/signal/request.json"))
    const study=runtime.signalLag(samples,request)
    if(study.source!==read("viz/examples/signal/study.viz")||!standard.has(study.pearson_definition))
      throw Error("The signal study needs its checked charts and correlation definition")
    for(const {name,definition} of [study.curve,study.trace]){
      if(program(e,study.source,name).id!==definition)throw Error("Changed signal chart "+name)
    }
    const pearson=program(e,"use std::stats::pearson_from_centered;","pearson_from_centered")
    if(pearson.id!==study.pearson_definition)throw Error("Unexpected correlation definition")
    fixture(e,"Delayed sensor pulses · JSON","viz/examples/signal/delayed.json")
    json(e,"Checked delay and pair · JSON","signal-request",study.request)
    e.input={kind:"signal",rows:study.samples,unit:study.unit,step_ms:study.step_ms}
    e.signal={input:study.input,identity:study.identity,lag:study.lag,pairs:study.correlation.n,
      delay_s:study.delay_s,pearson_definition:study.pearson_definition}
    e.command="viz signal-lag delayed.json signal-request.json"
  }
  for(const [id,field,release] of [["flow","gyre","halton"],["flow-cell","cell","cluster"]]){
    const e=card(id)
    const source=read("viz/examples/flow.viz")
    for(const axis of ["u","v"])program(e,source,field+"_"+axis)
    const flow=runtime.flowField(source,{u:field+"_u",v:field+"_v"})
    const helper=program(e,"use std::flow::flow_advance_axis;","flow_advance_axis")
    if(flow.advance.id!==advance.id||helper.id!==advance.id)throw Error("Unexpected Flow trajectory helper")
    e.flow={id:flow.id,advance:flow.advance.id,dependency_groups:flow.dependency_groups}
    const path="viz/examples/flow/"+release+".json"
    fixture(e,"Seed and step request · JSON",path)
    fixture(e,"Velocity fields · .viz","viz/examples/flow.viz")
    e.command="viz flow-plan flow.viz "+field+"_u "+field+"_v "+release+".json"
  }
  for(const [id,grid] of [["volume","plume"],["volume-strata","strata"]]){
    const e=card(id)
    const surface=card("volume-"+grid+"-surface")
    const generated=grid==="plume"
    if(generated)for(const example of [e,surface])program(example,"use std::geometry::thermal_plume;","thermal_plume")
    for(const helper of ["isoline_fraction","isoline_determinant"])
      program(e,"use std::geometry::"+helper+";",helper)
    for(const helper of ["level_crossing","surface_lighting"])
      program(surface,"use std::geometry::"+helper+";",helper)
    const path="viz/examples/volume/"+grid+".json"
    for(const example of [e,surface])fixture(example,generated?"Grid description · JSON":"Scalar grid · JSON",path)
    fixture(e,"Native view · JSON","examples/volume/view.json")
    const dataName=generated?grid:"strata.json"
    e.command="viz volume-plan "+dataName+" view.json"
    const input=generated?null:decodeVolume(JSON.parse(read(path)))
    const recipe=generated?runtime.thermalVolume():await runtime.volumeGrid(input.metadata,input.values)
    try{
      const defaults=volumeSurfaceDefaults(grid,{...recipe.metadata,range:recipe.plan.range})
      const viewport=[480,340]
      const {plan,identity}=recipe.frame(viewport,defaults.view,defaults.voxel,"surface")
      if(!plan.surface||!identity)throw Error("Missing checked surface for "+surface.id)
      const request={style:"surface",viewport,view:defaults.view,inspect:defaults.voxel,expected_identity:identity}
      const requestFile=grid+"-surface"
      json(surface,"Checked surface frame · JSON",requestFile,request)
      surface.command="viz volume-plan "+dataName+" "+requestFile+".json"
      surface.surface={profile:"viz-lang:volume-surface@1",scene:grid,grid:plan.grid,plan,request,
        value_units:recipe.metadata.value_units,spatial_units:recipe.metadata.spatial_units}
      // A reproducible central slice of each public grid. The interactive
      // page uses this same extractor and request when the level changes.
      const volume={...recipe.metadata,values:recipe.takeValues()}
      const voxel=volume.dimensions.map(n=>Math.floor(n/2))
      const axis=2,index=voxel[axis]
      const {range:[lo,hi],values,...plane}=volumeContourPlane(volume,axis,index)
      const level=lo+(hi-lo)/2
      const checked=await runtime.contours({...plane,level},values)
      const replay=await volumeContourReplay(volume,recipe.plan.grid,grid,axis,index,checked)
      if(!replay.request.expected_identity||!replay.segments)throw Error("Missing checked contour for "+id)
      const file=grid+"-contours"
      json(e,"Contour request · JSON",file,replay.request)
      e.contour={...replay,command:"viz volume-contours "+grid+" "+file+".json",
        view:{format:"viz-volume-view@1",scene:grid,grid:recipe.plan.grid,camera:[.5,.28,1.85],
          threshold:generated?160:300,opacity:80,clip:false,voxel,axis,contour:level}}
    }finally{recipe.destroy()}
  }
  const atlas="viz/examples/atlas/data/"
  fixture(card("atlas-match"),"Observation and reference sites · JSON",atlas+"dateline-match.json")
  card("atlas-match").command="viz match dateline-match.json"
  fixture(card("atlas"),"Land boundaries · GeoJSON",atlas+"earth-land-110m.geojson")
  fixture(card("atlas-local"),"Pacific training set · GeoJSON",atlas+"pacific-training.geojson")
  fixture(card("atlas-placement"),"Placement · JSON",atlas+"placement.json")
  fixture(card("atlas-placement"),"Aircraft model · GLB","viz/examples/aircraft/research_aircraft.glb")
  for(const [name,path,label] of [["lunar_features","moon-features.json","USGS features"],["apollo_sites","apollo-sites.json","NASA landing sites"]]){
    const chart=studioSample(name)
    program(card("atlas-moon"),chart.programs[0].source)
    const moon=card("atlas-moon")
    moon.assets.push({...chart.assets[0],label:name+" · JSON"})
    moon.command??=chart.command
    for(const e of [chart,moon])fixture(e,label+" · JSON",atlas+path)
  }
  for(const [id,name] of [["atlas-launch","altitude"],["atlas-launch","orbit_path"],["atlas-orbit","lunar_range"]]){
    const e=card(id),sample=studioSample(name)
    program(e,sample.programs[0].source)
    e.assets.push({...sample.assets[0],label:name+" · JSON"})
    e.command??=sample.command
  }
  const rank=library.find(d=>d.name==="linked_decile_rank")
  const density=library.find(d=>d.name==="linked_density_gain")
  // The chosen cells are populated in the public examples. A replay opens
  // the overlay only, leaving the brush and readback up to the visitor.
  for(const [e,cell] of [[studioSample("braid"),[16,24]],[studioSample("spiral"),[16,16]],[stream,[14,10]]]){
    const {name,source}=e.programs[0]
    const recipe=compiler.projectionDensity(source,name,e===stream)
    if(!recipe||recipe.gainDefinitionId!==density.id||!e.actions.includes("density"))
      throw Error("No checked density plan for "+name)
    const withCell=route=>route.replace(/(#|$)/,"?density="+cell.join(",")+"$1")
    const input=e===stream?"normalized.arrows 2401":name+".arrows "+e.input.rows
    const target=cell.join(" ")
    e.projection_density={...recipe,cell,route:withCell(e.route),offline:withCell(e.offline),
      command:"viz stream-review "+name+".viz "+name+" "+input+" --brush-cell "+target+" --density-cell "+target}
    link(e,rank.id)
    link(e,density.id)
  }
  const standardFraction=library.find(d=>d.module==="charts"&&d.name==="brush_fraction")
  const fractionSample=studioSample("std_brush_fraction")
  if(fractionSample.programs[0]?.id!==standardFraction?.id||fractionSample.input?.rows!==28)
    throw Error("Missing checked 28-bin selected fraction reference")
  const arrow=stream.assets.find(a=>a.href==="./gallery-data/normalized.arrows")
  fractionSample.assets.push({...arrow,label:"Original ridge · Arrow IPC"})
  const brush=[0,0,0.5,1],slice=[0,1]
  const empty_bin_policy="Omit empty bins. Show zero when a populated bin has no selected rows."
  fractionSample.input.histogram_reference={bins:28,brush,slice,empty_bin_policy,asset:arrow.href,sha256:arrow.sha256}
  for(const [e,bin] of [[studioSample("braid"),36],[studioSample("spiral"),32],[stream,8]]){
    const {name,source}=e.programs[0]
    const counted=e===stream,rows=counted?2401:e.input.rows
    const recipe=compiler.histogramChart(source,name,rows,{counted})
    const native=counted?recipe:compiler.histogramChart(source,name,rows,{counted:true})
    if(!recipe||recipe.definition!==standardFraction.id||native?.definition!==standardFraction.id||
       recipe.producerCounted!==counted||native.producerCounted!==true||
       recipe.producerRows!==rows||native.producerRows!==rows||bin>=recipe.bins||
       recipe.automaticReadbackBytes!==0||!e.actions.includes("fraction"))
      throw Error("No checked selected fraction plan for "+name)
    const withBin=route=>route.replace(/(#|$)/,"?fraction="+bin+"$1")
    const file=counted?"normalized.arrows":name+".arrows"
    const asset=counted?{kind:"arrow-ipc",href:arrow.href,sha256:arrow.sha256}:
      {kind:"dense",generator:e.input.generator,file}
    e.histogram_chart={...recipe,producer_chart:name,bin,brush,slice,empty_bin_policy,asset,native_recipe_id:native.id,
      route:withBin(e.route),offline:withBin(e.offline),
      command:"viz stream-review "+name+".viz "+name+" "+file+" "+rows+
        " --brush 0 0 0.5 1 --slice 0 1 --brush-fraction --fraction-bin "+bin}
    const port="density-line"
    const line=compiler.histogramChart(source,name,rows,{counted,port})
    const nativeLine=counted?line:compiler.histogramChart(source,name,rows,{counted:true,port})
    const {cell,shaderHash,side}=e.projection_density
    if(!line||line.port!==port||line.densityLine?.shaderHash!==shaderHash||
       line.definition!==standardFraction.id||nativeLine?.definition!==standardFraction.id||
       line.bins!==side||line.automaticReadbackBytes!==0||!e.actions.includes(port))
      throw Error("No checked density line for "+name)
    const column=name==="spiral",direction=column?"column":"row"
    const fixed=cell[column?0:1],slot=cell[column?1:0]
    const half=column?[0,0,1,.5]:brush
    const withLine=route=>route.replace(/(#|$)/,"?density="+cell.join(",")+"&line="+direction+"$1")
    e.density_line={...line,producer_chart:name,bin:slot,cell,direction,brush:half,slice,empty_bin_policy,
      asset,native_recipe_id:nativeLine.id,route:withLine(e.route),offline:withLine(e.offline),
      command:"viz stream-review "+name+".viz "+name+" "+file+" "+rows+
        " --brush "+half.join(" ")+" --slice 0 1 --density-line "+direction+" "+fixed+
        " --fraction-bin "+slot+" --fraction-counts"}
    const other=column?"row":"column"
    const compare=route=>route.replace(/(#|$)/,"&compareLine="+other+","+slot+"$1")
    if(!e.actions.includes("compare-lines"))throw Error("No density comparison for "+name)
    e.density_line.comparison={direction:other,index:slot,
      route:compare(e.density_line.route),offline:compare(e.density_line.offline),
      command:e.density_line.command+" --compare-line "+other+" "+slot}
    if(!e.actions.includes("compare-histogram")||fixed>=recipe.bins)
      throw Error("No histogram comparison for "+name)
    const mixed=route=>compare(route.replace(/(#|$)/,"?density="+cell.join(",")+"&line=histogram$1"))
    e.density_line.mixed={direction:other,index:slot,bin:fixed,brush,slice,
      route:mixed(e.route),offline:mixed(e.offline),
      command:"viz stream-review "+name+".viz "+name+" "+file+" "+rows+
        " --brush 0 0 0.5 1 --slice 0 1 --brush-fraction --compare-line "+other+" "+slot+
        " --fraction-bin "+fixed+" --fraction-counts"}
    link(e,standardFraction.id)
  }
  for(const e of entries){
    if(!e.context||!e.related.length||(!e.programs.length&&!e.assets.length))throw Error("Incomplete gallery entry "+e.id)
    e.library.sort()
  }
  const index={format:"viz-lang:gallery@1",checker,examples:entries}
  writeFileSync(output+"/gallery.json",JSON.stringify(index)+"\n")
  console.log("Indexed",entries.length,"examples and",seen.size,"public assets")
  return index
}

// Keep search and the reverse catalogue usable before a visitor loads Wasm or
// the larger index. Only validated standard-library symbols go into the HTML.
export function decorateGallery(html,index){
  const matches=new Map(index.examples.map(e=>[e.id,e]))
  return html.replace(/data-example="([a-z0-9_-]+)"/g,(attribute,id)=>{
    const {library,projection_density:map,histogram_chart:fraction,density_line:line,tide_interval:interval}=matches.get(id)??{}
    if(interval)attribute+=' data-tide-interval="'+encodeURIComponent(JSON.stringify(interval))+'"'
    if(map){
      if(!Array.isArray(map.cell)||map.cell.length!==2||map.cell.some(n=>!Number.isInteger(n)||n<0||n>=32))
        throw Error("Invalid gallery density cell for "+id)
      attribute+=' data-density-cell="'+map.cell.join(",")+'"'
    }
    if(fraction){
      if(!Number.isInteger(fraction.bins)||fraction.bins<4||fraction.bins>128||
        !Number.isInteger(fraction.bin)||fraction.bin<0||fraction.bin>=fraction.bins)
        throw Error("Invalid gallery fraction bin for "+id)
      attribute+=' data-fraction-bin="'+fraction.bin+'"'
    }
    if(line){
      if(!map||!["row","column"].includes(line.direction)||line.cell?.join(",")!==map.cell.join(","))
        throw Error("Invalid gallery density line for "+id)
      attribute+=' data-density-line="'+line.direction+'"'
      attribute+=' data-compare-line="'+line.comparison.direction+','+line.comparison.index+'"'
    }
    if(!library||library.some(key=>!/^([a-z0-9_]+)::([a-z0-9_]+)$/.test(key)))
      throw Error("Invalid gallery dependency list for "+id)
    return library.length?attribute+' data-library="'+library.join(" ")+'"':attribute
  })
}
