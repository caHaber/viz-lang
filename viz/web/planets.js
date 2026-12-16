// Textures and pipelines are persistent. Camera changes write one 160 byte
// uniform. The shader, projection conventions and layout come from Wasm.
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
    try{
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
    }catch(error){
      texture.destroy()
      throw error
    }
  }
}

async function planetGPU(canvas,device,shader,photo,land,onMaterial) {
  const format=navigator.gpu.getPreferredCanvasFormat()
  const module=device.createShaderModule({label:"viz-lang · planetary atlas",code:shader.wgsl})
  const pipeline=await device.createRenderPipelineAsync({layout:"auto",
    vertex:{module,entryPoint:"fullscreen"},fragment:{module,entryPoint:"planet",targets:[{format}]}})
  const sampler=device.createSampler({addressModeU:"repeat",addressModeV:"clamp-to-edge",
    minFilter:"linear",magFilter:"linear",mipmapFilter:"linear"})
  const make=textureFactory(device)
  const target=canvas.getContext("webgpu")
  if(!target)throw Error("WebGPU canvas unavailable")
  target.configure({device,format,alphaMode:"opaque"})
  const placeholder=device.createTexture({label:"Unloaded planetary map binding",size:[1,1],format:"rgba8unorm",
    usage:GPUTextureUsage.TEXTURE_BINDING})
  const uniform=device.createBuffer({size:shader.uniform_bytes,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST})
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
  },destroy(){groups.clear();materials.destroy();placeholder.destroy();uniform.destroy();target.unconfigure()}}
}

export async function createPlanetRenderer(canvas,device,shader,maps,land,{
  initial=earthOnly,onMaterial=()=>{}
}={}) {
  // Start decoding the requested photograph while the pipeline compiles.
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
  const renderer=await planetGPU(canvas,device,shader,photo,land,onMaterial)
  await renderer.load(initial)
  return renderer
}
