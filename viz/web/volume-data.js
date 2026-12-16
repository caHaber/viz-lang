export const volumeFormat="viz-volume@1"
const maximumDimension=128
const maximumBytes=maximumDimension**3*4
export const volumeFileBytes=Math.ceil(maximumBytes/3)*4+16_384
const spatialUnits=new Set(["mm","cm","m","km"])
const axes=["X","Y","Z"]
const fileFields=new Set(["format","title","provenance","data_kind","frame","order","sample_type","spatial_units",
  "value_units","dimensions","spacing","origin","extent","data_base64"])

const triple=(value,test)=>Array.isArray(value)&&value.length===3&&value.every(test)
function nonempty(value,limit){return typeof value==="string"&&value.trim()&&value.length<=limit}

export function volumeMetadata(spec){
  if(!spec||spec.format!==volumeFormat||spec.frame!=="local-cartesian-z-up"||spec.order!=="x-fastest"||spec.sample_type!=="float32-le")
    throw Error("Declare viz-volume@1, local Cartesian Z up, X-fastest order and little-endian Float32 samples.")
  if(!nonempty(spec.title,100)||!nonempty(spec.provenance,600)||!["synthetic","observed","unspecified"].includes(spec.data_kind))
    throw Error("Provide a title, provenance and data kind.")
  if(!spatialUnits.has(spec.spatial_units)||!nonempty(spec.value_units,32))
    throw Error("Declare spatial units (mm, cm, m or km) and value units.")
  const {dimensions,spacing,origin,extent}=spec
  if(!triple(dimensions,n=>Number.isInteger(n)&&n>=2&&n<=maximumDimension))
    throw Error("Each grid dimension must contain 2 to "+maximumDimension+" samples.")
  if(!triple(spacing,n=>Number.isFinite(n)&&n>=1e-9&&n<=1e9)||!triple(origin,n=>Number.isFinite(n)&&Math.abs(n)<=1e12))
    throw Error("Supply finite origins and positive spacing on all three axes.")
  const centres=dimensions.map((n,i)=>[origin[i],origin[i]+(n-1)*spacing[i]])
  if(!Array.isArray(extent)||extent.length!==3||!centres.every(([lo,hi],i)=>{
    const pair=extent[i]
    return Array.isArray(pair)&&pair.length===2&&pair.every(Number.isFinite)&&
      Math.abs(pair[0]-lo)<=1e-9*spacing[i]&&Math.abs(pair[1]-hi)<=1e-9*spacing[i]&&hi>lo
  }))throw Error("Extent must match the first and last sample centres on each axis.")
  const widths=dimensions.map((n,i)=>n*spacing[i])
  if(Math.min(...widths)/Math.max(...widths)<1e-5)
    throw Error("The grid aspect ratio exceeds the supported 100,000:1 display range.")
  return {format:volumeFormat,title:spec.title.trim(),provenance:spec.provenance.trim(),data_kind:spec.data_kind,
    frame:spec.frame,order:spec.order,sample_type:spec.sample_type,spatial_units:spec.spatial_units,
    value_units:spec.value_units.trim(),dimensions:[...dimensions],spacing:[...spacing],origin:[...origin],
    extent:centres}
}

function volumeValues(metadata,values,ingestedBytes){
  let min=Infinity,max=-Infinity
  for(const value of values){
    if(!Number.isFinite(value)||Math.abs(value)>1e18)throw Error("Samples must be finite and within ±10¹⁸.")
    min=Math.min(min,value)
    max=Math.max(max,value)
  }
  return {...metadata,values,range:[min,max],ingestedBytes}
}

export function generateVolume(spec,sampler){
  const metadata=volumeMetadata(spec)
  const [nx,ny,nz]=metadata.dimensions
  const values=new Float32Array(nx*ny*nz)
  for(let z=0;z<nz;z++)for(let y=0;y<ny;y++)for(let x=0;x<nx;x++){
    values[x+nx*(y+ny*z)]=sampler(2*x/(nx-1)-1,2*y/(ny-1)-1,2*z/(nz-1)-1)
  }
  return volumeValues(metadata,values,0)
}

export function decodeVolume(spec,ingestedBytes=0){
  const metadata=volumeMetadata(spec)
  for(const field of Object.keys(spec)){
    if(!fileFields.has(field))throw Error("Unknown volume file field: "+field)
  }
  const count=metadata.dimensions.reduce((a,b)=>a*b)
  const base64=spec.data_base64
  if(typeof base64!=="string"||base64.length!==Math.ceil(count*4/3)*4)
    throw Error("Embedded sample bytes must match the checked dimensions.")
  let raw
  try{raw=atob(base64)}catch{throw Error("Sample bytes must be valid Base64.")}
  if(raw.length!==count*4)throw Error("Embedded sample bytes must match the checked dimensions.")
  if(btoa(raw)!==base64)throw Error("Sample bytes must use canonical Base64.")
  const bytes=Uint8Array.from(raw,char=>char.charCodeAt(0))
  const wire=new DataView(bytes.buffer)
  const values=new Float32Array(count)
  for(let i=0;i<count;i++)values[i]=wire.getFloat32(i*4,true)
  return {metadata,values,ingestedBytes:ingestedBytes||bytes.byteLength}
}

export function checkVolume(spec,ingestedBytes=0){
  const checked=decodeVolume(spec,ingestedBytes)
  return volumeValues(checked.metadata,checked.values,checked.ingestedBytes)
}

export function volumeTransfer(range,position,opacity){
  const [low,high]=range.map(Math.fround)
  const threshold=position===0?low:position===1?high:Math.fround(low+(high-low)*position)
  return {threshold:Math.min(high,Math.max(low,threshold)),opacity:Math.fround(opacity)}
}

export function sampleVoxel(volume,x,y,z){
  const [nx,ny,nz]=volume.dimensions
  if(![x,y,z].every(Number.isInteger)||x<0||y<0||z<0||x>=nx||y>=ny||z>=nz)
    throw Error("Voxel index is outside the checked dimensions.")
  return volume.values[x+nx*(y+ny*z)]
}

export function voxelCoordinates(volume,indices){
  return volume.origin.map((value,i)=>value+indices[i]*volume.spacing[i])
}

export function volumeSlice(volume,axis,index){
  const horizontal=axis===0?1:0
  const vertical=axis===2?1:2
  const width=volume.dimensions[horizontal],height=volume.dimensions[vertical]
  return {width,height,horizontal,vertical,axes:[axes[horizontal],axes[vertical]],
    origin:[volume.origin[horizontal],volume.origin[vertical]],
    spacing:[volume.spacing[horizontal],volume.spacing[vertical]],
    pixel(indices){return [indices[horizontal],height-1-indices[vertical]]},
    voxel(x,y){
      const indices=[0,0,0]
      indices[axis]=index
      indices[horizontal]=x
      indices[vertical]=height-1-y
      return indices
    }}
}

export function volumeContourPlane(volume,axis,index){
  const {width,height,horizontal,vertical,origin,spacing}=volumeSlice(volume,axis,index)
  const [nx,ny]=volume.dimensions
  const strides=[1,nx,nx*ny]
  const start=index*strides[axis]
  const values=new Float32Array(width*height)
  let minimum=Infinity,maximum=-Infinity
  for(let y=0;y<height;y++)for(let x=0;x<width;x++){
    const value=volume.values[start+x*strides[horizontal]+y*strides[vertical]]
    values[x+y*width]=value
    minimum=Math.min(minimum,value)
    maximum=Math.max(maximum,value)
  }
  return {dimensions:[width,height],origin,spacing,spatial_units:volume.spatial_units,
    value_units:volume.value_units,values,range:[minimum,maximum]}
}

// A replay contains identities and scalar parameters only. Never copy an
// uploaded filename, dataset metadata or sample bytes into the request.
export async function volumeContourReplay(volume,grid,scene,axis,index,checked){
  const contourProfile="viz-lang:volume-contours@1"
  async function contourIdentity(grid,normal,slice,plane){
    if(!globalThis.crypto?.subtle)return null
    const data=JSON.stringify([contourProfile,grid,normal,slice,plane])
    const digest=await crypto.subtle.digest("SHA-256",new TextEncoder().encode(data))
    return Array.from(new Uint8Array(digest),byte=>byte.toString(16).padStart(2,"0")).join("")
  }
  const identity=await contourIdentity(grid,axis,index,checked.identity).catch(()=>null)
  return {
    profile:contourProfile,placement:"checked Wasm CPU",
    input:scene==="local"?"original-volume.json":scene,
    request:{axis,index,level:checked.level,expected_grid:grid,
      ...(identity?{expected_identity:identity}:{})},
    plane_identity:checked.identity,
    coordinate:volume.origin[axis]+index*volume.spacing[axis],
    spatial_units:checked.spatial_units,value_units:checked.value_units,
    segments:checked.segments.length,automatic_readback_bytes:checked.automatic_readback_bytes,
  }
}

export function thermalVolumeSpec(){
  const dimensions=[64,56,64],spacing=[5,5,4],origin=[-157.5,-137.5,2]
  return {format:volumeFormat,title:"Thermal plume",provenance:"Synthetic temperature anomaly sampled from the checked std::geometry::thermal_plume definition.",
    data_kind:"synthetic",frame:"local-cartesian-z-up",order:"x-fastest",sample_type:"float32-le",spatial_units:"m",value_units:"K anomaly",
    dimensions,spacing,origin,extent:origin.map((o,i)=>[o,o+spacing[i]*(dimensions[i]-1)])}
}

// Shared by the live route and the gallery's guarded native frame request.
// Pick a plane crossing each field, keeping the physical aspect ratio.
export function volumeSurfaceDefaults(scene,metadata){
  if(scene!=="plume"&&scene!=="strata")throw Error("Choose a public scalar field.")
  const plume=scene==="plume"
  const threshold=plume?250:625
  const [nx,ny,nz]=metadata.dimensions
  const voxel=[Math.floor(nx/2),Math.floor(ny/2),Math.floor(nz/2)]
  return {view:{yaw:plume?.68:2.58,pitch:plume?.21:.68,zoom:2.2,
    ...volumeTransfer(metadata.range,threshold/1000,1),clip:null},voxel,axis:2,threshold}
}
