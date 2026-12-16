import {orbitMath} from "./navigation.js"

export const atlasPlacementFormat="viz-atlas-placement@1"
export const atlasSphereMetres=6_371_000
export const atlasGlbBytes=4*1024*1024
export const atlasPlacementBytes=Math.ceil(atlasGlbBytes/3)*4+16_384
export const atlasDisplayScales=[1,10,100,1000,10000,100000]
const axes=new Set(["gltf-y-up-z-forward","aircraft-z-up-x-forward"])
const fields=new Set(["format","title","provenance","data_kind","frame","metres_per_model_unit",
  "model_axes","heading_deg","origin","display_exaggeration","glb_base64"])
const {rad,basis,add,mul,toEye,toWorld}=orbitMath
const object=value=>value!==null&&typeof value==="object"&&!Array.isArray(value)
const finite=(value,low,high)=>Number.isFinite(value)&&value>=low&&value<=high

export function checkAtlasPlacement(value){
  if(!object(value)||value.format!==atlasPlacementFormat)
    throw Error("Choose an Atlas placement manifest with format "+atlasPlacementFormat+".")
  if(Object.keys(value).some(key=>!fields.has(key)))throw Error("Unsupported placement field. Declare frame and height policy explicitly.")
  if(typeof value.title!=="string"||!value.title.trim()||value.title.length>100||
      typeof value.provenance!=="string"||!value.provenance.trim()||value.provenance.length>600)
    throw Error("Provide a title and a provenance description for the placed model.")
  if(!["synthetic","observed","unspecified"].includes(value.data_kind))
    throw Error("Data kind must be synthetic, observed or unspecified.")
  if(value.frame!=="Earth display sphere")throw Error("Placement requires the Earth display-sphere frame.")
  if(!axes.has(value.model_axes))throw Error("Specify a supported right-handed model basis.")
  if(!finite(value.metres_per_model_unit,1e-6,1e6))throw Error("Specify positive metres per model unit.")
  if(!finite(value.heading_deg,0,360)||value.heading_deg===360)
    throw Error("Specify heading in clockwise degrees from true north in [0, 360).")
  const origin=value.origin
  if(!object(origin)||Object.keys(origin).some(key=>!["lon_deg","lat_deg","height_m","height_policy"].includes(key))||
      origin.height_policy!=="above-reference-sphere")
    throw Error("Declare height above the reference sphere. Terrain and ellipsoid datums require an external conversion.")
  if(!finite(origin.lon_deg,-180,180)||!finite(origin.lat_deg,-90,90)||Math.abs(origin.lat_deg)===90)
    throw Error("Specify east longitude within ±180° and a spherical latitude strictly between the poles.")
  if(!finite(origin.height_m,0,500_000))throw Error("Specify a height from 0 to 500,000 metres above the reference sphere.")
  if(!atlasDisplayScales.includes(value.display_exaggeration))throw Error("Choose a 1× to 100,000× object display scale.")
  if(value.glb_base64!==undefined&&(typeof value.glb_base64!=="string"||
      value.glb_base64.length>atlasPlacementBytes||!/^[A-Za-z0-9+/]+={0,2}$/.test(value.glb_base64)))
    throw Error("Embedded GLB bytes must be Base64 and at most 4 MiB.")
  const {glb_base64,...metadata}=value
  return {...metadata,title:value.title.trim(),provenance:value.provenance.trim(),origin:{...origin}}
}

export function atlasEmbeddedGlb(base64){
  if(typeof base64!=="string")throw Error("Choose a GLB file alongside the placement manifest.")
  try{
    const buffer=atob(base64)
    if(buffer.length>atlasGlbBytes)throw Error()
    return Uint8Array.from(buffer,character=>character.charCodeAt(0))
  }catch{throw Error("Embedded GLB bytes must be Base64 and at most 4 MiB.")}
}

export function atlasPortablePlacement(metadata,bytes){
  let raw=""
  for(let i=0;i<bytes.length;i+=32_768)raw+=String.fromCharCode(...bytes.subarray(i,i+32_768))
  return {...metadata,glb_base64:btoa(raw)}
}

export async function decodeAtlasGlb(runtime,bytes){
  if(bytes.byteLength>atlasGlbBytes)throw Error("Choose a GLB file up to 4 MiB.")
  // The existing decoder checks the container, accessors, indices and node
  // matrices. Enforce this view's static, untextured subset before decoding.
  let gltf
  try{
    const view=new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength)
    if(view.getUint32(0,true)!==0x46546c67||view.getUint32(4,true)!==2||
        view.getUint32(8,true)!==bytes.byteLength||view.getUint32(16,true)!==0x4e4f534a)throw Error()
    const end=20+view.getUint32(12,true)
    if(end>bytes.byteLength)throw Error()
    gltf=JSON.parse(new TextDecoder().decode(bytes.subarray(20,end)))
  }catch{throw Error("The asset needs a valid embedded GLB 2.0 JSON chunk.")}
  if(["images","textures","animations","skins","extensionsRequired"].some(key=>gltf?.[key]?.length)||
      (Array.isArray(gltf?.meshes)&&gltf.meshes.some(mesh=>Array.isArray(mesh?.primitives)&&
        mesh.primitives.some(primitive=>primitive?.targets?.length)))){
    throw Error("Atlas displays static, untextured GLB meshes. Remove textures, animation, skins, morph targets and required extensions.")
  }
  const mesh=await runtime.decodeGltf(bytes)
  if(mesh.positions.length>32768||mesh.triangles.length>8192)
    throw Error("Atlas places up to 32,768 decoded vertices and 8,192 triangles.")
  return mesh
}

export function atlasPlacementWorld(metadata,positions){
  const {origin,heading_deg,model_axes,metres_per_model_unit,display_exaggeration}=metadata
  const frame=basis(origin.lon_deg,origin.lat_deg)
  const anchor=mul(frame[2],1+origin.height_m/atlasSphereMetres)
  const angle=heading_deg*rad
  const cos=Math.cos(angle),sin=Math.sin(angle)
  const displayedUnit=metres_per_model_unit*display_exaggeration
  const points=positions.map(([x,y,z])=>{
    const [east,north,up]=model_axes==="aircraft-z-up-x-forward"?[-y,x,z]:[-x,z,y]
    if(Math.hypot(east,north,up)*displayedUnit>1_000_000)
      throw Error("Choose a smaller display scale. Local geometry must stay within 1,000 km of its anchor.")
    const scale=displayedUnit/atlasSphereMetres
    return add(anchor,toWorld(frame,[(east*cos+north*sin)*scale,(north*cos-east*sin)*scale,up*scale]))
  })
  return {anchor,points}
}

export function atlasSphereVisible([x,y,depth]){
  const r2=x*x+y*y
  return r2>1||depth>=Math.sqrt(Math.max(0,1-r2))-1e-10
}

export function atlasPlacementFaces(mesh,points,frame,size,width,height){
  const projected=points.map(point=>{
    const eye=toEye(frame,point)
    return {visible:atlasSphereVisible(eye),x:width/2+eye[0]*size,y:height/2-eye[1]*size,depth:eye[2]}
  })
  const faces=[]
  for(const [i,triangle] of mesh.triangles.entries()){
    const [a,b,c]=triangle.map(index=>projected[index])
    if(!a.visible||!b.visible||!c.visible)continue
    if(Math.max(a.x,b.x,c.x)<0||Math.min(a.x,b.x,c.x)>width||
        Math.max(a.y,b.y,c.y)<0||Math.min(a.y,b.y,c.y)>height)continue
    faces.push({triangle:[a,b,c],depth:a.depth+b.depth+c.depth,color:mesh.colors[i]})
  }
  return faces.sort((a,b)=>a.depth-b.depth)
}
