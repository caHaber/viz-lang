// Textures and pipelines are persistent. Camera changes write one 160 byte
// uniform. The shader, projection conventions and layout come from Wasm.
import {orbitMath} from "./navigation.js"

function coastlines(collection) {
  const w=4096,h=w/2,texture=new OffscreenCanvas(w,h),ctx=texture.getContext("2d")
  ctx.fillStyle="#8dc8c6";ctx.fillRect(0,0,w,h)
  ctx.fillStyle="#f1cf9d";ctx.strokeStyle="#926740";ctx.lineWidth=.85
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

async function planetGPU(canvas,runtime,images) {
  const device=await runtime.device(),shader=runtime.planet()
  const format=navigator.gpu.getPreferredCanvasFormat()
  const module=device.createShaderModule({label:"viz-lang · planetary atlas",code:shader.wgsl})
  const pipeline=await device.createRenderPipelineAsync({layout:"auto",
    vertex:{module,entryPoint:"fullscreen"},fragment:{module,entryPoint:"planet",targets:[{format}]}})
  const uniform=device.createBuffer({size:shader.uniform_bytes,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST})
  const sampler=device.createSampler({addressModeU:"repeat",addressModeV:"clamp-to-edge",
    minFilter:"linear",magFilter:"linear",mipmapFilter:"linear"})
  const make=textureFactory(device)
  const textures=images.map((img,i)=>make(img,["Blue Marble","Lunar reconnaissance","Natural Earth"][i]))
  const group=device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries:[
    {binding:0,resource:{buffer:uniform}},{binding:1,resource:sampler},
    ...textures.map((t,i)=>({binding:2+i,resource:t.createView()}))
  ]})
  const target=canvas.getContext("webgpu")
  if(!target)throw Error("WebGPU canvas unavailable")
  target.configure({device,format,alphaMode:"opaque"})
  const v=new Float32Array(shader.uniform_bytes/4)
  return {backend:"WebGPU",frame(s){
    const {width:w,height:h,frame:b,mode,earth,moon}=s
    const dx=canvas.width/w,dy=canvas.height/h
    v.set([w,h,dx,mode, ...b[0],s.spin[0], ...b[1],s.spin[1], ...b[2],s.focal,
      ...s.pivot,s.distance, ...earth, ...moon,
      s.center[0]/360,s.center[1]/360,s.size,+s.lunar, ...s.sun,s.grid, +s.outline,dx,dy,0])
    device.queue.writeBuffer(uniform,0,v)
    const enc=device.createCommandEncoder()
    const pass=enc.beginRenderPass({colorAttachments:[{view:target.getCurrentTexture().createView(),loadOp:"clear",storeOp:"store"}]})
    pass.setPipeline(pipeline);pass.setBindGroup(0,group);pass.draw(3);pass.end()
    device.queue.submit([enc.finish()])
  },destroy(){for(const t of textures)t.destroy();uniform.destroy();target.unconfigure()}}
}

// A browser without WebGPU can still rotate the actual maps and the two-body
// model. Limit software resolution so large canvases remain interactive.
function planetCPU(canvas,images,reason) {
  const ctx=canvas.getContext("2d",{alpha:false})
  const scratch=new OffscreenCanvas(1,1),c=scratch.getContext("2d",{willReadFrequently:true})
  const maps=images.map(source=>{
    const w=Math.min(2048,source.naturalWidth||source.width),h=w/2
    scratch.width=w;scratch.height=h;c.drawImage(source,0,0,w,h)
    return {w,h,rgba:c.getImageData(0,0,w,h).data}
  })
  const {toEye,sub}=orbitMath
  let out
  return {backend:"CPU",reason,frame(s){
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
      const map=maps[moon?1:s.outline?2:0]
      const p=4*(Math.floor((u-Math.floor(u))*map.w)+map.w*Math.min(map.h-1,Math.floor(v*map.h)))
      let mix=0
      if(s.grid>0&&mode!==2){
        const a=360*(u-.5)/s.grid,b=180*(v-.5)/s.grid
        if(Math.min(Math.abs(a-Math.round(a)),Math.abs(b-Math.round(b)))*s.grid*size*(mode===0?Math.PI*2:1)/360<.52)mix=.42
      }
      for(let l=0;l<3;l++)pixels[k+l]=map.rgba[p+l]*brightness*(1-mix)+244*mix
    }
    c.putImageData(out,0,0);ctx.drawImage(scratch,0,0,canvas.width,canvas.height)
  },destroy(){}}
}

export async function createPlanetRenderer(canvas,runtime,maps,land,{software=false}={}) {
  const images=await Promise.all([atlasImage(maps.earth),atlasImage(maps.moon),coastlines(land)])
  if(software)return planetCPU(canvas,images,"Software renderer requested")
  try{return await planetGPU(canvas,runtime,images)}
  catch(error){return planetCPU(canvas,images,error.message)}
}
