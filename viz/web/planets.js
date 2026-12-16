// Textures and pipelines are persistent. Camera changes write one 160 byte
// uniform. The shader, projection conventions and layout come from Wasm.
import {orbitMath} from "./navigation.js"

const coastSea=[141,200,198],coastLand=[241,207,157],coastEdge=[146,103,64]
const materialKeys=["earth","moon","outline"]
const earthOnly=["earth"],moonOnly=["moon"],outlineOnly=["outline"],spaceMaps=["earth","moon"]

export function planetLayers({mode,lunar,outline}){
  return mode===2?spaceMaps:lunar?moonOnly:outline?outlineOnly:earthOnly
}

function planetMaterials(prepare,onMaterial,release=()=>{}){
  const entries=Object.fromEntries(materialKeys.map(key=>[key,{state:"idle",preparations:0}]))
  let closed=false
  function open(key){
    const asset=entries[key]
    if(asset.state!=="idle"||closed)return asset.pending
    asset.state="loading"
    asset.preparations++
    const start=performance.now()
    asset.pending=Promise.resolve().then(()=>prepare(key)).then(material=>{
      if(closed){release(material);return}
      Object.assign(asset,{state:"ready",material,ms:performance.now()-start})
      onMaterial(key)
    },error=>{
      if(closed)return
      Object.assign(asset,{state:"unavailable",error:error?.message??String(error),ms:performance.now()-start})
      onMaterial(key)
    })
    return asset.pending
  }
  return {
    prime:keys=>Promise.all(keys.map(open)),
    ensure(keys){
      for(const key of keys)open(key)
      const missing=keys.filter(key=>entries[key].state!=="ready")
      if(!missing.length)return {state:"ready"}
      const failed=missing.find(key=>entries[key].state==="unavailable")
      return failed?{state:"unavailable",keys:[failed],error:entries[failed].error}:{state:"loading",keys:missing}
    },
    get:key=>entries[key].material?.resource,
    report:()=>Object.fromEntries(materialKeys.map(key=>{
      const {state,preparations,material,ms}=entries[key]
      return [key,{state,preparations,logicalBytes:material?.bytes??0,size:material?[...material.size]:null,ms:ms??null}]
    })),
    destroy(){
      closed=true
      for(const entry of Object.values(entries)){
        if(entry.material)release(entry.material)
        entry.material=undefined
      }
    },
  }
}

function coastlines(collection,w=4096) {
  const h=w/2,texture=new OffscreenCanvas(w,h)
  const ctx=texture.getContext("2d",{willReadFrequently:true})
  ctx.fillStyle="rgb("+coastSea.join(",")+")";ctx.fillRect(0,0,w,h)
  ctx.fillStyle="rgb("+coastLand.join(",")+")";ctx.strokeStyle="rgb("+coastEdge.join(",")+")";ctx.lineWidth=.85*w/4096
  for(const {geometry:g} of collection.features) {
    if(!g)continue
    for(const polygon of g.type==="Polygon"?[g.coordinates]:g.coordinates) {
      ctx.beginPath()
      for(const ring of polygon){
        ring.forEach(([lon,lat],i)=>{
          const x=(lon+180)*w/360,y=(90-lat)*h/180
          if(i)ctx.lineTo(x,y);else ctx.moveTo(x,y)
        })
        ctx.closePath()
      }
      ctx.fill("evenodd");ctx.stroke()
    }
  }
  return texture
}
async function atlasImage(url) {
  const img=new Image()
  img.src=url
  await img.decode()
  return img
}

// A filtered draw per mip level avoids CPU resampling of the raw maps.
function textureFactory(device) {
  const module=device.createShaderModule({label:"viz-lang · map mip filter",code:[
    "@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f{",
    "  let p=array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));",
    "  return vec4f(p[i],0,1);}",
    "@group(0) @binding(0) var tex:texture_2d<f32>;",
    "@group(0) @binding(1) var filterMap:sampler;",
    "@fragment fn fs(@builtin(position) p:vec4f)->@location(0) vec4f{",
    "  let size=max(vec2u(1),textureDimensions(tex)/2u);",
    "  return textureSampleLevel(tex,filterMap,p.xy/vec2f(size),0);}"
  ].join("\n")})
  const format="rgba8unorm",sampler=device.createSampler({minFilter:"linear",magFilter:"linear"})
  const pipeline=device.createRenderPipeline({layout:"auto",vertex:{module,entryPoint:"vs"},fragment:{module,entryPoint:"fs",targets:[{format}]}})
  return (source,label)=>{
    const w=source.naturalWidth||source.width,h=source.naturalHeight||source.height
    const size=[w,h],mipLevelCount=1+Math.floor(Math.log2(Math.max(w,h)))
    const texture=device.createTexture({label,size,format,mipLevelCount,
      usage:GPUTextureUsage.COPY_DST|GPUTextureUsage.TEXTURE_BINDING|GPUTextureUsage.RENDER_ATTACHMENT})
    device.queue.copyExternalImageToTexture({source},{texture},size)
    const enc=device.createCommandEncoder()
    const view=i=>texture.createView({baseMipLevel:i,mipLevelCount:1})
    let from=view(0)
    for(let i=1;i<mipLevelCount;i++) {
      const to=view(i)
      const group=device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries:[
        {binding:0,resource:from},{binding:1,resource:sampler}
      ]})
      const pass=enc.beginRenderPass({colorAttachments:[{view:to,loadOp:"clear",storeOp:"store"}]})
      pass.setPipeline(pipeline);pass.setBindGroup(0,group);pass.draw(3);pass.end()
      from=to
    }
    device.queue.submit([enc.finish()])
    return texture
  }
}

async function planetGPU(canvas,runtime,photo,land,onMaterial) {
  const device=await runtime.device(),shader=runtime.planet()
  const format=navigator.gpu.getPreferredCanvasFormat()
  const module=device.createShaderModule({label:"viz-lang · planetary atlas",code:shader.wgsl})
  const pipeline=await device.createRenderPipelineAsync({layout:"auto",
    vertex:{module,entryPoint:"fullscreen"},fragment:{module,entryPoint:"planet",targets:[{format}]}})
  const uniform=device.createBuffer({size:shader.uniform_bytes,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST})
  const sampler=device.createSampler({addressModeU:"repeat",addressModeV:"clamp-to-edge",
    minFilter:"linear",magFilter:"linear",mipmapFilter:"linear"})
  const make=textureFactory(device)
  const target=canvas.getContext("webgpu")
  if(!target){uniform.destroy();throw Error("WebGPU canvas unavailable")}
  target.configure({device,format,alphaMode:"opaque"})
  const placeholder=device.createTexture({label:"Unloaded planetary map binding",size:[1,1],format:"rgba8unorm",
    usage:GPUTextureUsage.TEXTURE_BINDING})
  const groups=new Map()
  const labels={earth:"Blue Marble",moon:"Lunar reconnaissance",outline:"Natural Earth"}
  const materials=planetMaterials(async key=>{
    const raster=key==="outline"?coastlines(land):await photo(key)
    const texture=make(raster,labels[key])
    const size=[texture.width,texture.height]
    let bytes=0
    for(let i=0;i<texture.mipLevelCount;i++)bytes+=4*Math.max(1,texture.width>>i)*Math.max(1,texture.height>>i)
    if(key==="outline")raster.width=raster.height=1
    return {resource:texture,size,bytes}
  },key=>{
    for(const keys of groups.keys())if(keys.includes(key))groups.delete(keys)
    onMaterial(key)
  },material=>{
    void device.queue.onSubmittedWorkDone().catch(()=>{}).then(()=>material.resource.destroy())
  })
  const v=new Float32Array(shader.uniform_bytes/4)
  return {backend:"WebGPU",load:materials.prime,ensure:materials.ensure,materials:materials.report,frame(s){
    const {width:w,height:h,frame:b,mode,earth,moon}=s
    const dx=canvas.width/w,dy=canvas.height/h
    v.set([w,h,dx,mode, ...b[0],s.spin[0], ...b[1],s.spin[1], ...b[2],s.focal,
      ...s.pivot,s.distance, ...earth, ...moon,
      s.center[0]/360,s.center[1]/360,s.size,+s.lunar, ...s.sun,s.grid, +s.outline,dx,dy,0])
    device.queue.writeBuffer(uniform,0,v)
    const enc=device.createCommandEncoder()
    const pass=enc.beginRenderPass({colorAttachments:[{view:target.getCurrentTexture().createView(),loadOp:"clear",storeOp:"store"}]})
    const keys=planetLayers(s)
    let group=groups.get(keys)
    if(!group){
      group=device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries:[
        {binding:0,resource:{buffer:uniform}},{binding:1,resource:sampler},
        ...materialKeys.map((key,i)=>({binding:2+i,
          resource:(keys.includes(key)?materials.get(key):placeholder).createView()})),
      ]})
      groups.set(keys,group)
    }
    pass.setPipeline(pipeline);pass.setBindGroup(0,group);pass.draw(3);pass.end()
    device.queue.submit([enc.finish()])
  },destroy(){materials.destroy();placeholder.destroy();uniform.destroy();target.unconfigure()}}
}

// Two four-bit coverage weights share one byte per texel. Pure ocean, land
// and outline colours are exact. Only their antialiased mixtures are quantized.
function coastPalette(){
  const palette=new Uint8ClampedArray(256*3)
  for(let land=0;land<=15;land++)for(let edge=0;edge<=15-land;edge++){
    const p=3*(land*16+edge)
    for(let c=0;c<3;c++)palette[p+c]=((15-land-edge)*coastSea[c]+land*coastLand[c]+edge*coastEdge[c])/15
  }
  return palette
}

function encodeCoastMask(source,ctx){
  const {width:w,height:h}=source
  const indices=new Uint8Array(w*h)
  const [seaR,seaG,seaB]=coastSea,[landR,landG,landB]=coastLand,[edgeR,edgeG,edgeB]=coastEdge
  // Invert the red and green mixtures around ocean. The three palette
  // colours have independent red/green deltas, so two channels suffice.
  const ar=landR-seaR,ag=landG-seaG,br=edgeR-seaR,bg=edgeG-seaG
  const scale=15/(ar*bg-ag*br)
  const stripRows=128
  for(let y=0;y<h;y+=stripRows){
    const rgba=ctx.getImageData(0,y,w,Math.min(stripRows,h-y)).data
    for(let i=0,p=y*w;i<rgba.length;i+=4,p++){
      const r=rgba[i],g=rgba[i+1],b=rgba[i+2]
      if(r===seaR&&g===seaG&&b===seaB)continue
      if(r===landR&&g===landG&&b===landB){indices[p]=240;continue}
      if(r===edgeR&&g===edgeG&&b===edgeB){indices[p]=15;continue}
      const land=Math.min(15,Math.max(0,Math.round(scale*((r-seaR)*bg-(g-seaG)*br))))
      const edge=Math.min(15-land,Math.max(0,Math.round(scale*(ar*(g-seaG)-ag*(r-seaR)))))
      indices[p]=land*16+edge
    }
  }
  return {w,h,indices}
}

function readCoastMask(land,width){
  const raster=coastlines(land,width)
  const mask=encodeCoastMask(raster,raster.getContext("2d"))
  raster.width=raster.height=1
  return mask
}

function coastDetailWorker(){
  // The same routines run on both threads. A Blob keeps the standalone Atlas
  // self-contained without a worker URL that depends on the hosted site.
  const script=[
    `const coastSea=${JSON.stringify(coastSea)},coastLand=${JSON.stringify(coastLand)},coastEdge=${JSON.stringify(coastEdge)}`,
    coastlines.toString(),encodeCoastMask.toString(),readCoastMask.toString(),
    "onmessage=({data})=>{const mask=readCoastMask(data,4096);postMessage(mask,[mask.indices.buffer])}"
  ].join("\n")
  const url=URL.createObjectURL(new Blob([script],{type:"text/javascript"}))
  try{return new Worker(url)}
  finally{URL.revokeObjectURL(url)}
}

// A browser without WebGPU can still rotate the actual maps and the two-body
// model. Limit software resolution so large canvases remain interactive.
function planetCPU(canvas,photo,land,reason,onDetail,onMaterial) {
  const ctx=canvas.getContext("2d",{alpha:false})
  const scratch=new OffscreenCanvas(1,1),c=scratch.getContext("2d",{willReadFrequently:true})
  const materials=planetMaterials(async key=>{
    if(key==="outline"){
      const mask=readCoastMask(land,2048)
      return {resource:mask,size:[mask.w,mask.h],bytes:mask.indices.byteLength}
    }
    const source=await photo(key)
    const w=Math.min(2048,source.naturalWidth||source.width),h=w/2
    const raster=new OffscreenCanvas(w,h),reader=raster.getContext("2d",{willReadFrequently:true})
    reader.drawImage(source,0,0,w,h)
    const rgba=reader.getImageData(0,0,w,h).data
    raster.width=raster.height=1
    return {resource:{w,h,rgba},size:[w,h],bytes:rgba.byteLength}
  },onMaterial)
  const palette=coastPalette()
  let detailedMask,detailWorker,detailStatus="idle"
  function stopDetailWorker(){
    detailWorker?.terminate();detailWorker=null
  }
  function requestDetail(){
    detailStatus="loading"
    function unavailable(){
      stopDetailWorker();detailStatus="unavailable"
    }
    try{
      detailWorker=coastDetailWorker()
      detailWorker.onmessage=({data})=>{
        detailedMask=data
        stopDetailWorker();detailStatus="ready";onDetail()
      }
      detailWorker.onerror=event=>{event.preventDefault();unavailable()}
      detailWorker.onmessageerror=unavailable
      detailWorker.postMessage(land)
    }catch{unavailable()}
  }
  const {toEye,sub}=orbitMath
  let out,photoSampling="nearest"
  return {backend:"CPU",reason,load:materials.prime,ensure:materials.ensure,materials:()=>{
    const report=materials.report()
    report.outline.detailLogicalBytes=detailedMask?.indices.byteLength??0
    return report
  },
    get coastDetail(){return detailStatus},get photoSampling(){return photoSampling},frame(s){
    const {width,height,frame:b,mode,size}=s
    const scale=Math.min(1,Math.sqrt(360000/(width*height)))
    const w=Math.max(1,Math.round(width*scale)),h=Math.max(1,Math.round(height*scale))
    if(!out||out.width!==w||out.height!==h){
      scratch.width=w;scratch.height=h;out=c.createImageData(w,h)
    }
    const bodies=[s.earth,s.moon].map(sphere=>{
      const e=toEye(b,sub(sphere,s.pivot));e[2]-=s.distance
      return [...e,sphere[3]]
    })
    const pixels=out.data
    // Keep the existing overview path while it covers the software raster.
    // At high zoom use the original vector raster's texel-centred coverage.
    const circumference=(mode===0?Math.PI*2:1)*size*w/width
    const overviewMask=materials.get("outline")
    const maps=[materials.get("earth"),materials.get("moon")]
    if(s.outline&&!s.lunar&&mode!==2&&circumference>overviewMask.w&&detailStatus==="idle")requestDetail()
    const detailed=!!detailedMask&&s.outline&&!s.lunar&&mode!==2&&circumference>overviewMask.w
    const photoDetail=s.placementPhoto&&mode!==2&&!s.outline&&!s.lunar&&circumference>maps[0].w
    const linear=detailed||photoDetail
    photoSampling=photoDetail?"bilinear":"nearest"
    for(let j=0,k=0;j<h;j++)for(let i=0;i<w;i++,k+=4){
      let x=((i+.5)/w-.5)*width,y=(.5-(j+.5)/h)*height,z=0
      let u,v,moon=+s.lunar,brightness=1,spin=0,hit=true
      if(mode===1){
        u=.5+s.center[0]/360+x/size;v=.5-(s.center[1]/360+y/size)*2
        hit=v>=0&&v<=1
      }else{
        if(mode===0){
          x/=size;y/=size;const d=1-x*x-y*y
          if(d<0)hit=false
          else {z=Math.sqrt(d);brightness=.72+.3*z-.12*(x-y)}
        }else{
          z=-s.focal
          const len=Math.sqrt(x*x+y*y+z*z)
          x/=len;y/=len;z/=len
          let near=Infinity
          for(let m=0;m<2;m++){
            const e=bodies[m],r=e[3],a=e[0]*x+e[1]*y+e[2]*z
            const d=r*r-(e[0]-a*x)**2-(e[1]-a*y)**2-(e[2]-a*z)**2
            if(d>0&&a>0&&a-Math.sqrt(d)<near){near=a-Math.sqrt(d);moon=m}
          }
          if(near===Infinity)hit=false
          else {
            const e=bodies[moon];spin=s.spin[moon]
            x=(near*x-e[0])/e[3];y=(near*y-e[1])/e[3];z=(near*z-e[2])/e[3]
          }
        }
        if(hit){
          const nx=b[0][0]*x+b[1][0]*y+b[2][0]*z,ny=b[0][1]*x+b[1][1]*y+b[2][1]*z,nz=b[0][2]*x+b[1][2]*y+b[2][2]*z
          u=.5+(Math.atan2(ny,nx)-spin)/(2*Math.PI);v=.5-Math.asin(Math.max(-1,Math.min(1,nz)))/Math.PI
          if(mode===2)brightness=.1+1.1*Math.max(0,nx*s.sun[0]+ny*s.sun[1]+nz*s.sun[2])**.65
        }
      }
      pixels[k+3]=255
      if(!hit){pixels[k]=12;pixels[k+1]=24;pixels[k+2]=39;continue}
      const land=!moon&&s.outline
      const map=land?(detailed?detailedMask:overviewMask):maps[moon?1:0]
      const wrappedU=u-Math.floor(u)
      let p,right,below,diagonal,dx,dy
      let interpolate=false
      if(linear){
        const tx=wrappedU*map.w-.5,ty=v*map.h-.5
        const left=Math.floor(tx),top=Math.floor(ty)
        const x0=left<0?map.w-1:left,x1=x0===map.w-1?0:x0+1
        const y0=Math.max(0,top),y1=Math.min(map.h-1,top+1)
        p=y0*map.w+x0
        right=y0*map.w+x1
        below=y1*map.w+x0
        diagonal=y1*map.w+x1
        if(land){
          p=map.indices[p]
          right=map.indices[right]
          below=map.indices[below]
          diagonal=map.indices[diagonal]
          interpolate=p!==right||p!==below||p!==diagonal
        }else interpolate=true
        dx=tx-left;dy=ty-top
      }else{
        p=Math.floor(wrappedU*map.w)+map.w*Math.min(map.h-1,Math.floor(v*map.h))
        if(land)p=map.indices[p]
      }
      let mix=0
      if(s.grid>0&&mode!==2){
        const a=360*(u-.5)/s.grid,b=180*(v-.5)/s.grid
        if(Math.min(Math.abs(a-Math.round(a)),Math.abs(b-Math.round(b)))*s.grid*size*(mode===0?Math.PI*2:1)/360<.52)mix=.42
      }
      const rgba=land?palette:map.rgba
      const stride=land?3:4
      const base=p*stride
      if(interpolate){
        right*=stride;below*=stride;diagonal*=stride
        for(let l=0;l<3;l++){
          const a=rgba[base+l],b=rgba[right+l]
          const c=rgba[below+l],d=rgba[diagonal+l]
          const upper=a+(b-a)*dx,lower=c+(d-c)*dx
          pixels[k+l]=(upper+(lower-upper)*dy)*brightness*(1-mix)+244*mix
        }
      }else{
        for(let l=0;l<3;l++)pixels[k+l]=rgba[base+l]*brightness*(1-mix)+244*mix
      }
    }
    c.putImageData(out,0,0);ctx.drawImage(scratch,0,0,canvas.width,canvas.height)
  },destroy(){stopDetailWorker();materials.destroy();detailedMask=null}}
}

export async function createPlanetRenderer(canvas,runtime,maps,land,{
  software=false,initial=earthOnly,onDetail=()=>{},onMaterial=()=>{}
}={}) {
  // Start the requested photograph's decode in parallel with device setup.
  // Once copied into a sampled resource, the decoded image can be released.
  const opening=new Map(initial.filter(key=>key!=="outline").map(key=>
    [key,atlasImage(maps[key]).then(image=>({image}),error=>({error}))]))
  async function photo(key){
    const pending=opening.get(key)
    if(!pending)return atlasImage(maps[key])
    opening.delete(key)
    const {image,error}=await pending
    if(error)throw error
    return image
  }
  let renderer
  if(software)renderer=planetCPU(canvas,photo,land,"Software renderer requested",onDetail,onMaterial)
  else{
    try{renderer=await planetGPU(canvas,runtime,photo,land,onMaterial)}
    catch(error){renderer=planetCPU(canvas,photo,land,error.message,onDetail,onMaterial)}
  }
  await renderer.load(initial)
  return renderer
}
