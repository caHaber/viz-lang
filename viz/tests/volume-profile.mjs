// Compare each axis with the public slice reader, independently of the profile
// implementation. An optional native executable must agree on every row and ID.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"
import {checkVolume,sampleVoxel,voxelCoordinates} from "../web/volume-data.js"

const native=process.argv[2]
const root=new URL("../../",import.meta.url)
const read=file=>readFileSync(new URL(file,root))
const runtime=await createRuntime(readFileSync(process.argv[3]||new URL("target/viz/viz.wasm",root)),{compute:"wasm"})
try{
  const plume=runtime.thermalVolume()
  const shelf=checkVolume(JSON.parse(read("viz/examples/volume/strata.json")))
  // Use only file metadata in the checked device recipe.
  const {values,range,ingestedBytes,...metadata}=shelf
  const recipe=await runtime.volumeGrid(metadata,values)
  for(const [scene,grid,checked] of [
    ["plume",{...plume.metadata,values:plume.values},plume],["strata",shelf,recipe],
  ]){
    const ids=new Set()
    const [nx,ny,nz]=grid.dimensions
    for(const axis of [0,1,2]){
      const voxel=[0,ny-1,nz-2]
      const p=runtime.volumeProfile(scene,axis,voxel,checked.plan.grid)
      assert.equal(p.format,"viz-lang:volume-profile@1")
      assert.equal(p.grid,checked.plan.grid)
      assert.equal(p.field_id,checked.field_id)
      assert.deepEqual(p.coordinates,voxelCoordinates(grid,voxel))
      assert.deepEqual(p.units,[grid.spatial_units,grid.value_units])
      assert.equal(p.selected_row,voxel[axis])
      assert.equal(p.rows.length,grid.dimensions[axis])
      const expected=p.rows.map((_,i)=>{
        const index=voxel.slice()
        index[axis]=i
        return [voxelCoordinates(grid,index)[axis],sampleVoxel(grid,...index)]
      })
      assert.deepEqual(p.rows,expected)
      assert.equal(p.source,read("viz/examples/"+p.chart+".viz").toString())
      const bound=await runtime.prepare(p.source,p.chart,p.rows)
      assert.equal(bound.execution.id,p.definition)
      assert.deepEqual(bound.series[0].points,expected.map(([x,y])=>[x,y,0]))
      if(native){
        const output=execFileSync(native,["volume-profile",scene,"-"],{input:JSON.stringify(p.request)})
        assert.deepEqual(JSON.parse(output),p)
      }
      ids.add(p.identity)
      voxel[axis]=(voxel[axis]+1)%grid.dimensions[axis]
      assert.throws(()=>runtime.volumeProfile(scene,axis,voxel,p.grid,p.identity),{code:"E_STALE"})
    }
    assert.equal(ids.size,3)
    assert.throws(()=>runtime.volumeProfile(scene,0,[nx,0,0]),{code:"E_VOLUME"})
    assert.throws(()=>runtime.volumeProfile(scene,3),{code:"E_VOLUME_PROFILE"})
    assert.throws(()=>runtime.volumeProfile(scene,1,null,"0".repeat(64)),{code:"E_STALE"})
  }
  assert.throws(()=>runtime.volumeProfile("local"),{code:"E_VOLUME_PROFILE"})
  recipe.destroy()
  plume.destroy()
}finally{runtime.destroy()}
assert.throws(()=>runtime.volumeProfile("plume"),{code:"E_VOLUME_HANDLE"})
console.log("Volume profiles agree on all three axes, signed sample-centre coordinates, values and guarded requests"+(native?" with native parity":""))
