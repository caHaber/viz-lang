// Check downloads independently of the Studio factories. Pass a native
// binary to also run every illustrated query from a fresh downloads folder.
import {createHash} from "node:crypto"
import {execFileSync} from "node:child_process"
import {basename,join,resolve} from "node:path"
import {readFileSync,writeFileSync,mkdtempSync,rmSync} from "node:fs"
import assert from "node:assert/strict"
import {createRuntime} from "../web/engine.js"
import {denseArrow} from "../web/gallery-dense.js"
import {decodeVolume,volumeSurfaceDefaults} from "../web/volume-data.js"

const build=resolve(process.env.VIZ_GALLERY_INDEX_DIR??"target/viz")
const index=JSON.parse(readFileSync(join(build,"gallery.json"),"utf8"))
const native=process.argv[2]&&resolve(process.argv[2])
const gallery=readFileSync("viz/web/examples.html","utf8")
const runtime=await createRuntime(readFileSync(join(build,"viz.wasm")),{compute:"wasm"})
const {compiler}=runtime
const library=new Map(compiler.library().definitions.map(d=>[d.module+"::"+d.name,d]))
const examples=new Map(index.examples.map(e=>[e.id,e]))
const cards=[...gallery.matchAll(/<a class="(?:hero|tile|chart-link)" href="([^"]+)" data-example="([^"]+)"/g)]
assert.equal(index.format,"viz-lang:gallery@1")
assert.deepEqual(index.examples.map(e=>[e.route,e.id]),cards.map(([,route,id])=>[route,id]))
assert.equal(index.examples.length,examples.size)
assert.deepEqual(new Set(index.examples.flatMap(e=>e.actions)),new Set(["brush","orbit","time","slice","surface","local","trace","review","match","density","follow","fraction","density-line","compare-lines","compare-histogram","interval","swap","arrow-review"]))
for(const e of index.examples){
  const opening=gallery.split('data-example="'+e.id+'"')[1].split(">")[0]
  assert.deepEqual(e.actions,opening.match(/data-actions="([^"]+)"/)?.[1].split(/\s+/)??[],e.id)
}
assert.deepEqual(new Set(index.examples.flatMap(e=>e.library)),new Set(library.keys()),
  "Every standard-library definition must have a linked example")
let programs=0,commands=0,arrows=0
const assets=new Set()
const algorithms=new Set()
const emit=(cwd,file,bytes)=>{
  assert.match(file,/^[a-z_0-9-]+\.(?:json|geojson|glb|arrows|viz)$/)
  if(cwd)writeFileSync(join(cwd,file),bytes,{flag:"wx"})
}
const run=(e,cwd,command)=>{
  const [cmd,op,...args]=command.split(" ")
  assert.equal(cmd,"viz")
  assert.ok(["plot","graph","plan","compare","match","volume-plan","volume-contours","volume-profile","flow-plan","flow-profile","flight-plan","ridge-profile","signal-lag","align-time"].includes(op),op)
  assert.ok(args.every(a=>/^[a-z0-9_-]+(?:\.[a-z]+)?$/.test(a)),command)
  const reply=JSON.parse(execFileSync(native,[op,...args],{cwd,encoding:"utf8",maxBuffer:4<<20}))
  assert.ok(reply&&typeof reply==="object",e.id)
  if(op==="plot"&&e.input?.rows)assert.equal(reply.table.input_rows,e.input.rows,e.id)
  if(op==="graph")assert.equal(reply.root,e.programs[0].id)
  if(op==="match"){
    const input=JSON.parse(readFileSync(join(cwd,args[0])))
    assert.equal(input.data_kind,"synthetic")
    assert.equal(input.coordinate_reference,"OGC:CRS84")
    const wasm=runtime.match(input)
    for(const [i,row] of wasm.rows.entries()){
      if(row.distance_m!==undefined){
        assert.ok(Math.abs(row.distance_m-reply.rows[i].distance_m)<1e-7)
        row.distance_m=reply.rows[i].distance_m
      }
    }
    assert.deepEqual(reply,wasm)
  }
  if(op==="flight-plan")assert.equal(reply.chart.definition,e.programs[0].id)
  if(op==="align-time"){
    const [source,request]=args.map(name=>readFileSync(join(cwd,name),"utf8"))
    const replay=runtime.alignTime(source,JSON.parse(request))
    assert.deepEqual(reply,replay)
    assert.deepEqual(reply.interval,e.input.interval)
    assert.equal(reply.left.definition_id,e.programs[0].id)
    assert.equal(reply.right.definition_id,e.programs[1].id)
  }
  if(op==="signal-lag"){
    assert.equal(reply.format,"viz-lang:signal-lag@1")
    const [data,request]=args.map(name=>JSON.parse(readFileSync(join(cwd,name))))
    const checked=runtime.signalLag(data,request)
    assert.equal(reply.identity,checked.identity)
    assert.equal(reply.identity,e.signal.identity)
    assert.equal(reply.input,e.signal.input)
    assert.deepEqual(reply.selected,checked.selected)
    assert.equal(reply.pearson_definition,library.get("stats::pearson_from_centered").id)
    assert.equal(reply.curve.definition,e.programs[0].id)
    assert.equal(reply.trace.definition,e.programs[1].id)
    assert.equal(reply.best_lag,8)
  }
  if(op==="flow-plan"){
    assert.equal(reply.field.id,e.flow.id)
    assert.equal(reply.plan.advance_id,e.flow.advance)
    assert.equal(e.flow.advance,e.programs.find(p=>p.name==="flow_advance_axis").id)
    assert.deepEqual(reply.field.dependency_groups,e.flow.dependency_groups)
  }
  if(op==="flow-profile")assert.equal(reply.advance_id,e.input.profile.advance)
  if(op==="ridge-profile"){
    const request=JSON.parse(readFileSync(join(cwd,args[0])))
    assert.deepEqual(reply,runtime.ridgeProfile(request))
    assert.equal(reply.ordinals[e.input.profile.selected_row],e.input.profile.ordinal)
    assert.equal(reply.arrow_sha256,e.input.profile.ipc_sha256)
    assert.equal(reply.grid,e.input.profile.grid)
  }
  if(op==="volume-profile"||op==="flow-profile"||op==="ridge-profile"){
    assert.equal(reply.definition,e.programs[0].id)
    assert.equal(reply.identity,e.input.profile.identity)
    assert.deepEqual(reply.rows,JSON.parse(readFileSync(join(cwd,reply.chart+".json"))))
  }
  if(op==="volume-contours"){
    const c=e.contour
    assert.deepEqual(JSON.parse(readFileSync(join(cwd,args[1]))),c.request)
    assert.equal(reply.grid,c.request.expected_grid)
    assert.equal(reply.identity,c.request.expected_identity)
    assert.equal(reply.plane.identity,c.plane_identity)
    assert.equal(reply.coordinate,c.coordinate)
    assert.equal(reply.plane.segments.length,c.segments)
    assert.equal(reply.plane.value_units,c.value_units)
    assert.equal(reply.plane.spatial_units,c.spatial_units)
    assert.equal(reply.plane.level,c.view.contour)
    assert.equal(reply.plane.automatic_readback_bytes,0)
  }
  if(op==="volume-plan"&&e.surface){
    const {request,plan}=e.surface
    assert.deepEqual(JSON.parse(readFileSync(join(cwd,args[1]))),request)
    assert.equal(reply.identity,request.expected_identity)
    assert.deepEqual(reply.plan,plan)
    assert.equal(reply.request.style,"surface")
    assert.deepEqual(reply.request.inspect,request.inspect)
    assert.equal(reply.executed,false)
  }
  if(op==="plan"){
    assert.equal(reply.executed,false)
    const map=e.projection_density
    if(map){
      const p=e.programs[0]
      assert.deepEqual(reply.optional_projection_density,compiler.projectionDensity(p.source,p.name,false))
    }
  }
  commands++
}
try{
  for(const e of index.examples){
    const cwd=native?mkdtempSync(resolve("target","gallery-"+e.id+"-")):null
    try{
      assert.ok(e.title&&e.description&&e.context&&e.category,e.id)
      assert.ok(e.related.length>0)
      assert.equal(new Set(e.related).size,e.related.length)
      for(const id of e.related){
        assert.notEqual(id,e.id)
        assert.ok(examples.get(id)?.related.includes(e.id),e.id+" ↔ "+id)
      }
      for(const name of e.library)assert.ok(library.has(name),name)
      for(const p of e.programs){
        const checked=compiler.check(p.source)
        assert.equal(checked.checker,index.checker)
        const definition=checked.definitions[p.name]
        assert.equal(p.id,definition.id)
        assert.equal(p.kind,definition.kind)
        assert.deepEqual(p.parameters.map(c=>c.name),definition.parameters.map(c=>c.name))
        assert.deepEqual(p.fields,compiler.fields(p.source,p.name).map(({id,label,hash,control})=>({id,label,hash,control})))
        if(p.kind==="chart"){
          const graph=compiler.graph(p.source,p.name)
          assert.equal(p.mark,graph.nodes["presentation/kind"].metadata)
          assert.equal(p.missing,graph.nodes.missing.metadata.policy)
          assert.deepEqual(p.units,graph.nodes["presentation/units"]?.metadata.units)
          for(const [key,group] of Object.entries(graph.dependency_groups)){
            assert.deepEqual(p.dependencies[key],{key:group.key,definitions:group.definitions})
          }
        }
        emit(cwd,p.name+".viz",p.source)
        programs++
      }
      for(const asset of e.assets){
        assert.equal(asset.href,"./gallery-data/"+basename(asset.href))
        const bytes=readFileSync(join(build,asset.href))
        assert.equal(bytes.length,asset.bytes)
        assert.equal(createHash("sha256").update(bytes).digest("hex"),asset.sha256)
        emit(cwd,basename(asset.href),bytes)
        assets.add(asset.href)
        if(e.input?.kind==="typed"&&basename(asset.href)===e.programs[0].name+".arrows"){
          const rows=await runtime.inspectArrow(bytes)
          assert.equal(rows.rows,e.input.rows)
          assert.equal(rows.metadata["viz.definition"],e.programs[0].id)
          assert.deepEqual(rows.columns.map(c=>c.name),e.input.columns)
          const model=await runtime.prepareArrow(e.programs[0].source,null,bytes)
          assert.equal(model.execution.sampling.input_rows,e.input.rows)
          assert.ok(model.execution.sampling.retained_slots<=model.execution.sampling.budget)
          if(e.id==="studio-tide_watch"){
            assert.equal(model.execution.sampling.preserves_uncertainty,true)
            assert.deepEqual(e.tide_interval.gaps,model.execution.sampling.projected_gaps)
            assert.deepEqual(e.tide_interval.interval,[25199,26101])
            for(const row of [19647,38243,62571])assert.ok(model.execution.sampling.source_rows.includes(row))
          }
          arrows++
        }
      }
      if(e.id==="studio-envelope"){
        const input=side=>{
          const asset=e.assets.find(a=>a.href.endsWith("/buoy-"+side+".arrows"))
          return {ipc:readFileSync(join(build,asset.href)).toString("base64"),data_id:asset.sha256}
        }
        const {columns,rows,cells}=compiler.reviewArrow(input("before"),input("after"))
        assert.deepEqual({columns,rows,cells,description:e.arrow_review.description},e.arrow_review)
        assert.deepEqual([rows.before,rows.after,cells.values.count,cells.missingness.count],[4,5,8,2])
        arrows+=2
      }
      if(e.id==="gauges"){
        const source=readFileSync("viz/examples/gauges.viz","utf8")
        const request=JSON.parse(readFileSync("viz/examples/gauges.json","utf8"))
        assert.equal(readFileSync(join(build,"gallery-data/gauges.viz"),"utf8"),source)
        assert.deepEqual(JSON.parse(readFileSync(join(build,"gallery-data/gauges.json"))),request)
        const checked=runtime.alignTime(source,request)
        assert.equal(checked.format,"viz-time-alignment@1")
        assert.deepEqual(checked.interval,[20,60])
        assert.deepEqual(checked.interval,e.input.interval)
        assert.equal(checked.shared_elapsed_duration,40)
        assert.equal(checked.shared_observed_duration,17)
        assert.equal(checked.clock,"synthetic-local-0630-v1")
        assert.deepEqual(e.actions,["interval","follow"])
        assert.equal(e.input.kind,"time-alignment")
        assert.deepEqual(e.input.rows,[91,47])
        assert.deepEqual(e.input.rows,[request.left.rows.length,request.right.rows.length])
        for(const [side,name,index] of [["left","jetty",0],["right","lagoon",1]]){
          const {chart,rows,clock,budget}=request[side]
          assert.deepEqual(e.input[side],{chart,rows:rows.length,clock,budget})
          assert.equal(e.programs[index].name,name)
          assert.equal(e.programs[index].id,checked[side].definition_id)
          assert.ok(checked[side].display.length<=budget)
        }
        assert.equal(e.command,"viz align-time gauges.viz gauges.json")
        for(const id of ["studio-tide_watch","studio-tide_window","motion","buoys"])
          assert.ok(e.related.includes(id))
      }
      if(e.id==="buoys"){
        const [program]=e.programs
        assert.equal(program.name,"buoy_watch")
        assert.equal(program.mark,"scatter")
        assert.equal(program.missing,"gap")
        assert.deepEqual(program.units.slice(0,2),["°C","mg/L"])
        const original=readFileSync("viz/examples/buoys.json")
        assert.deepEqual(readFileSync(join(build,"gallery-data/buoys.json")),original)
        assert.deepEqual(readFileSync(join(build,"gallery-data/buoys.viz")),readFileSync("viz/examples/buoys.viz"))
        const {snapshots}=JSON.parse(original)
        assert.deepEqual(e.input.snapshots.map(({time,rows})=>[time,rows]),
          [["06:00",6],["09:00",6],["12:00",6],["15:00",5]])
        for(const [{time,rows},{time:checkedTime,asset}] of snapshots.map((snapshot,i)=>[snapshot,e.input.snapshots[i]])){
          assert.equal(time,checkedTime)
          assert.ok(e.assets.some(a=>a.href===asset))
          assert.deepEqual(JSON.parse(readFileSync(join(build,asset))),rows)
          const model=runtime.bind(program.source,program.name,rows)
          assert.deepEqual(model.selection_keys,{column:"station",kind:"string",values:rows.map(row=>row[0])})
        }
        assert.equal(e.command,"viz plot buoy_watch.viz buoy_watch buoy-watch-0600.json")
      }
      if(e.input?.kind==="dense"){
        const name=e.input.generator
        const rows=process.env.VIZ_GALLERY_FULL==="1"?1048576:e.input.sizes[0]
        const bytes=denseArrow(runtime,{name,id:e.programs[0].id,rows})
        const description=await runtime.inspectArrow(bytes)
        assert.equal(description.rows,rows)
        assert.equal(description.metadata["viz.definition"],e.programs[0].id)
        assert.equal(description.metadata["viz.generator"],name)
        assert.deepEqual(description.columns.map(c=>[c.name,c.type]),e.programs[0].parameters.map(p=>[p.name,"F32"]))
        emit(cwd,name+".arrows",bytes)
        algorithms.add(name)
        if(native)run(e,cwd,"viz plan "+name+".viz "+name+" "+name+".arrows")
        arrows++
      }
      if(e.actions.includes("density")){
        const {name,source}=e.programs[0]
        const {cell,command,offline,route,...recipe}=e.projection_density
        assert.deepEqual(recipe,compiler.projectionDensity(source,name,e.id==="stream"))
        assert.equal(Object.hasOwn(recipe,"suffix"),false)
        assert.equal(recipe.gainDefinitionId,library.get("links::linked_density_gain").id)
        assert.equal(recipe.bytes,8216)
        assert.equal(recipe.automaticReadbackBytes,0)
        assert.equal(recipe.cellInspectionBytes,12)
        assert.ok(cell.every(i=>Number.isInteger(i)&&i>=0&&i<recipe.side))
        for(const [link,original] of [[route,e.route],[offline,e.offline]]){
          const replay=new URL(link,"https://gallery.example/")
          assert.equal(replay.searchParams.get("density"),cell.join(","))
          replay.search=""
          assert.equal(replay.href,new URL(original,"https://gallery.example/").href)
        }
        const [column,row]=cell.map(String)
        const expected=["stream-review",name+".viz",name,e.id==="stream"?"normalized.arrows":name+".arrows",
          String(e.input?.rows??2401),"--brush-cell",column,row,"--density-cell",column,row]
        assert.deepEqual(command.split(" "),["viz",...expected])
        if(native&&process.env.VIZ_GALLERY_GPU==="1"){
          if(e.input?.kind==="dense")expected[4]=String(process.env.VIZ_GALLERY_FULL==="1"?1048576:e.input.sizes[0])
          const report=JSON.parse(execFileSync(native,expected,{cwd,encoding:"utf8"}))
          const density=report.projection_density
          assert.equal(density.resident_bytes,recipe.bytes)
          assert.equal(density.automatic_readback_bytes,0)
          assert.equal(density.explicit_inspection_bytes,recipe.cellInspectionBytes)
          const hit=density.cell_inspection
          assert.deepEqual([hit.column,hit.row],cell)
          assert.ok(hit.total>0)
          assert.equal(hit.selected,hit.total)
          commands++
        }
      }else assert.equal(e.projection_density,undefined)
      for(const [action,entry] of [["fraction",e.histogram_chart],["density-line",e.density_line]]){
        if(!e.actions.includes(action)){assert.equal(entry,undefined);continue}
        const {name,source}=e.programs[0]
        const {bin,brush,slice,producer_chart,asset,native_recipe_id,empty_bin_policy,command,offline,route,
          cell,direction,comparison,mixed,...recipe}=entry
        const counted=e.id==="stream",rows=e.input?.rows??2401
        const line=action==="density-line",column=direction==="column"
        const port=line?action:undefined
        assert.equal(producer_chart,name)
        assert.deepEqual(recipe,compiler.histogramChart(source,name,rows,{counted,port}))
        assert.equal(recipe.definition,library.get("charts::brush_fraction").id)
        assert.equal(recipe.automaticReadbackBytes,0)
        assert.equal(native_recipe_id,compiler.histogramChart(source,name,rows,{counted:true,port}).id)
        assert.deepEqual(brush,column?[0,0,1,0.5]:[0,0,0.5,1])
        assert.deepEqual(slice,[0,1])
        assert.match(empty_bin_policy,/Omit empty bins/)
        if(line){
          assert.deepEqual(cell,e.projection_density.cell)
          assert.ok(column||direction==="row")
          assert.equal(recipe.densityLine.shaderHash,e.projection_density.shaderHash)
          assert.equal(bin,cell[column?1:0])
          assert.ok(e.actions.includes("compare-lines"))
          const other=column?"row":"column"
          assert.equal(comparison.direction,other)
          assert.equal(comparison.index,bin)
          assert.equal(comparison.command,command+" --compare-line "+other+" "+bin)
          assert.ok(e.actions.includes("compare-histogram"))
          assert.equal(mixed.direction,other)
          assert.equal(mixed.index,bin)
          assert.deepEqual(mixed.brush,e.histogram_chart.brush)
          assert.deepEqual(mixed.slice,slice)
          assert.equal(mixed.bin,cell[column?0:1])
          assert.ok(mixed.bin<e.histogram_chart.bins)
          for(const [key,link] of [["offline",offline],["route",route]]){
            const expectedLink=link.replace(/(#|$)/,"&compareLine="+other+","+bin+"$1")
            assert.equal(comparison[key],expectedLink)
            assert.equal(mixed[key],expectedLink.replace("&line="+direction,"&line=histogram"))
          }
        }else assert.equal(bin,counted?8:Math.floor(recipe.bins/2))
        for(const [link,original] of [[route,e.route],[offline,e.offline]]){
          const replay=new URL(link,"https://gallery.example/")
          assert.deepEqual([...replay.searchParams],line?
            [["density",cell.join(",")],["line",direction]]:[["fraction",String(bin)]])
          replay.search=""
          assert.equal(replay.href,new URL(original,"https://gallery.example/").href)
        }
        const file=counted?basename(asset.href):asset.file
        if(counted)assert.equal(asset.sha256,e.assets.find(a=>a.href===asset.href).sha256)
        else assert.equal(asset.generator,e.input.generator)
        const expected=["stream-review",name+".viz",name,file,String(rows),
          "--brush",...brush.map(String),"--slice","0","1",
          ...line?["--density-line",direction,String(cell[column?0:1])]:["--brush-fraction"],
          "--fraction-bin",String(bin),...line?["--fraction-counts"]:[]]
        assert.deepEqual(command.split(" "),["viz",...expected])
        if(line)assert.deepEqual(mixed.command.split(" "),["viz",...expected.slice(0,5),
          "--brush","0","0","0.5","1","--slice","0","1","--brush-fraction",
          "--compare-line",mixed.direction,String(mixed.index),"--fraction-bin",String(mixed.bin),"--fraction-counts"])
        if(native&&process.env.VIZ_GALLERY_GPU==="1"){
          const testedRows=counted?rows:process.env.VIZ_GALLERY_FULL==="1"?1048576:e.input.sizes[0]
          expected[4]=String(testedRows)
          const report=JSON.parse(execFileSync(native,expected,{cwd,encoding:"utf8"}))
          const fraction=report.brush_fraction
          assert.equal(report.workload.brush_fraction.id,compiler.histogramChart(source,name,testedRows,{counted:true,port}).id)
          assert.deepEqual(report.workload.brush,brush)
          assert.deepEqual(report.workload.slice,slice)
          assert.equal(fraction.plan.automatic_readback_bytes,0)
          assert.equal(fraction.bin_inspection.bin,bin)
          assert.equal(fraction.bin_inspection.guard_code,0)
          assert.equal(fraction.bin_inspection.readback_bytes,line?32:24)
          if(line){
            assert.deepEqual(fraction.density_line.selector,{[direction]:cell[column?0:1]})
            assert.equal(fraction.plan.shared_density_bytes,e.projection_density.bytes)
            const {selected,total,mark}=fraction.bin_inspection
            assert.ok(total>0&&selected<=total)
            assert.ok(Math.abs(mark[1]-selected/total)<2e-7)
            const args=[...expected,"--compare-line",comparison.direction,String(comparison.index)]
            const dual=JSON.parse(execFileSync(native,args,{cwd,encoding:"utf8"}))
            assert.deepEqual(dual.comparison_fraction.density_line.selector,{[comparison.direction]:comparison.index})
            assert.deepEqual(dual.brush_fraction.bin_inspection.mark,mark)
            assert.equal(dual.comparison_fraction.bin_inspection.guard_code,0)
            assert.equal(dual.chart_resources.shared_density_bytes,8216)
            assert.equal(dual.transfers.explicit_inspection_bytes,64)
            assert.equal(dual.transfers.automatic_readback_bytes,0)
            const mix=mixed.command.split(" ").slice(1)
            mix[4]=String(testedRows)
            const pair=JSON.parse(execFileSync(native,mix,{cwd,encoding:"utf8"}))
            assert.equal(pair.workload.brush_fraction.bins,e.histogram_chart.bins)
            assert.deepEqual(pair.workload.brush,mixed.brush)
            assert.deepEqual(pair.comparison_fraction.density_line.selector,{[mixed.direction]:mixed.index})
            for(const output of [pair.brush_fraction,pair.comparison_fraction]){
              assert.equal(output.bin_inspection.bin,mixed.bin)
              assert.equal(output.bin_inspection.guard_code,0)
              assert.equal(output.activity.revision.producer,pair.brush_fraction.activity.revision.producer)
            }
            assert.equal(pair.transfers.automatic_readback_bytes,0)
            assert.equal(pair.transfers.explicit_inspection_bytes,64)
            if(counted){
              assert.equal(pair.brush_fraction.bin_inspection.total,179)
              assert.equal(pair.brush_fraction.bin_inspection.selected,99)
              assert.equal(pair.comparison_fraction.bin_inspection.total,4)
              assert.equal(pair.comparison_fraction.bin_inspection.selected,4)
            }
            commands+=2
          }
          commands++
        }
      }
      if(e.id==="studio-std_brush_fraction"){
        const reference=e.input.histogram_reference
        assert.equal(reference.bins,28)
        assert.equal(e.input.rows,28)
        assert.deepEqual(reference.brush,[0,0,0.5,1])
        assert.equal(e.programs[0].id,library.get("charts::brush_fraction").id)
        assert.equal(reference.sha256,e.assets.find(a=>a.href===reference.asset).sha256)
        const f32=Math.fround
        const normalized=JSON.parse(readFileSync("viz/examples/normalized.json","utf8"))
        const elevations=normalized.map(row=>f32(f32(row[2])/100))
        const low=Math.min(...elevations),span=f32(Math.max(...elevations)-low)
        const bins=Array.from({length:28},(_,bin)=>[bin,28,0,0])
        for(const [i,row] of normalized.entries()){
          const bin=Math.min(27,Math.floor(f32(f32(f32(elevations[i]-low)/span)*28)))
          bins[bin][2]++
          if(row[0]<=0)bins[bin][3]++
        }
        assert.deepEqual(JSON.parse(readFileSync(join(build,"gallery-data/std_brush_fraction.json"),"utf8")),bins)
        assert.deepEqual(new Set(e.related),new Set(["stream","studio-braid","studio-spiral","studio-std_histogram"]))
      }
      if(e.id==="stream"){
        const grid=e.source_grid
        assert.equal(grid.route,"/stream?study=source-row")
        const expected=["stream-review","streamed_ridge.viz","streamed_ridge","normalized.arrows","2401","--box",
          "-3","-3","0.35","3","3","1.10","--source-grid","49","--focus-row","101","--source-row","101"]
        assert.deepEqual(grid.command.split(" "),["viz",...expected])
        if(native&&process.env.VIZ_GALLERY_GPU==="1"){
          const report=JSON.parse(execFileSync(native,expected,{cwd,encoding:"utf8"}))
          assert.equal(report.source_focus.ordinal,grid.source_ordinal)
          assert.equal(report.source_row_inspection.retained_slot,101)
          assert.equal(report.source_row_inspection.readback_bytes,grid.source_inspection_bytes)
          assert.equal(report.source_focus.settings_upload_bytes,grid.focus_upload_bytes)
          assert.equal(report.source_focus.readback_bytes,grid.automatic_readback_bytes)
          commands++
        }
      }
      if(e.fixture){
        const packet=JSON.parse(readFileSync(join(build,"gallery-data/station-snapshot.json")))
        assert.equal(packet.id,e.programs[0].id)
        assert.equal(packet.checker,index.checker)
        assert.equal(packet.data_id,e.fixture.data_id)
        assert.equal(e.fixture.fixture_sha256,e.assets.find(a=>a.href.endsWith("/visual_fixture.json")).sha256)
        const results=e.fixture.edits.map(({id,value})=>{
          const field=e.programs[0].fields.find(f=>f.id===id)
          const checked=compiler.preview(packet.source,packet.name,[{id,hash:field.hash,value}])
          return compiler.reviewFixtures(checked.source,packet.name,packet.json,packet.fixture_review_json).fixtures[0]
        })
        assert.deepEqual(results.map(r=>r.status),["passed","failed","failed"])
        assert.deepEqual(results.slice(1).map(r=>r.diagnostic.details.name),["selection_slots","axis_range"])
      }
      if(native&&e.command)run(e,cwd,e.command)
      if(["volume","volume-strata"].includes(e.id)){
        assert.ok(e.programs.every(p=>!["level_crossing","surface_lighting"].includes(p.name)))
        assert.equal(e.contour.profile,"viz-lang:volume-contours@1")
        assert.equal(e.contour.request.index,e.contour.view.voxel[e.contour.view.axis])
        assert.equal(e.contour.request.expected_grid,e.contour.view.grid)
        assert.ok(e.contour.segments>0)
        if(native)run(e,cwd,e.contour.command)
      }
      if(e.surface){
        const {scene,request,plan}=e.surface
        assert.ok(["plume","strata"].includes(scene))
        assert.equal(e.id,"volume-"+scene+"-surface")
        assert.equal(e.surface.profile,"viz-lang:volume-surface@1")
        assert.deepEqual(e.actions,["surface","orbit","slice"])
        assert.ok(e.related.includes(scene==="plume"?"volume":"volume-strata"))
        assert.ok(e.programs.some(p=>p.name==="level_crossing"))
        assert.ok(e.programs.some(p=>p.name==="surface_lighting"))
        assert.ok(!e.contour&&e.assets.every(a=>!a.href.endsWith("-contours.json")))
        assert.equal(request.style,"surface")
        assert.equal(plan.max_steps,0)
        const specimen=scene==="strata"?decodeVolume(JSON.parse(readFileSync(join(build,"gallery-data/strata.json")))):null
        const recipe=specimen?await runtime.volumeGrid(specimen.metadata,specimen.values):runtime.thermalVolume()
        try{
          const defaults=volumeSurfaceDefaults(scene,{...recipe.metadata,range:recipe.plan.range})
          assert.deepEqual(request.view,defaults.view)
          assert.deepEqual(request.inspect,defaults.voxel)
          const replay=recipe.frame(request.viewport,request.view,request.inspect,request.style)
          assert.equal(replay.identity,request.expected_identity)
          assert.deepEqual(replay.plan,plan)
          assert.equal(e.surface.grid,plan.grid)
        }finally{recipe.destroy()}
      }
    }finally{if(cwd)rmSync(cwd,{recursive:true,force:true})}
  }
  assert.ok(algorithms.size>=5)
  assert.ok(arrows>=7)
  assert.throws(()=>denseArrow(runtime,{name:"braid",id:"stale",rows:65536}),/changed/)
  assert.deepEqual(index.examples.filter(e=>!e.programs.length).map(e=>e.id).sort(),["atlas","atlas-local","atlas-match","atlas-placement"])
  assert.deepEqual(index.examples.filter(e=>e.surface).map(e=>e.id).sort(),["volume-plume-surface","volume-strata-surface"])
  console.log(examples.size+" gallery records, "+programs+" checked programs, "+assets.size+" asset digests, "+arrows+" typed streams"+(native?", "+commands+" native commands":"")+" passed")
}finally{runtime.destroy()}
