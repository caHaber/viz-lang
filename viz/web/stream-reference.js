// Stream Lab's bounded Arrow fixture uses input order on both backends. The
// checked materialized chart preserves a null slot for each rejected ordinal.
const streamReferenceFilter="z >= 35.0 && z <= 110.0"
const streamReferenceEllipse=`
  fn footprint_trunc(x:f64)->f64 {
    if x<0.0 { ceil(x) } else { floor(x) }
  }
  fn footprint_axis(x:f64,low:f64,high:f64)->f64 {
    let lo=footprint_trunc(low*1024.0);
    let hi=footprint_trunc(high*1024.0);
    let offset=2.0*footprint_trunc(x*1024.0)-lo-hi;
    footprint_trunc((offset*1024.0)/(hi-lo))
  }
  fn footprint_contains(u:f64,v:f64)->bool {
    u*u + v*v <= 1048576.0
  }
`

export function createStreamReference(runtime,source,input,rows){
  if(source.split(streamReferenceFilter).length!==2)throw Error("The checked ridge reference filter has changed.")
  let original
  function slots(chart){
    const points=chart.series?.[0]?.points
    if(chart.series?.length!==1||chart.execution?.dropped!==0||points?.length!==rows)
      throw Error("The checked ridge reference did not preserve source ordinals.")
    return points
  }
  async function chart({shape,min,max}){
    if(!["box","ellipse"].includes(shape)||min?.length!==3||max?.length!==3||
      !min.every((value,i)=>Number.isFinite(value)&&Number.isFinite(max[i])&&value<=max[i]))
      throw RangeError("Expected ordered bounds for a box or ellipse.")
    const centimetres=n=>Math.round(n*100).toFixed(1)
    const literal=n=>Number.isInteger(n)?n.toFixed(1):String(n)
    const [x0,y0,x1,y1]=[min[0],min[1],max[0],max[1]].map(literal)
    let predicate=`x >= ${x0} && x <= ${x1} && y >= ${y0} && y <= ${y1} && z >= ${centimetres(min[2])} && z <= ${centimetres(max[2])}`
    if(shape==="ellipse"){
      predicate+=` && footprint_contains(footprint_axis(x,${x0},${x1}), footprint_axis(y,${y0},${y1}))`
    }
    const edition=(shape==="ellipse"?streamReferenceEllipse:"")+source.replace(streamReferenceFilter,predicate)
    const model=await runtime.prepareArrow(edition,"ridge_reference",input)
    slots(model)
    return model
  }
  async function prepareLookup(current){
    if(original)return
    const currentSlots=slots(current)
    const full=currentSlots.every(Boolean)?currentSlots:slots(await runtime.prepareArrow(source,"ridge_reference",input))
    if(!full.every(point=>Array.isArray(point)&&point.length===3&&point.every(Number.isFinite)))
      throw Error("The original ridge fixture has incomplete source ordinals.")
    original=full
  }
  function inspect(current,ordinal){
    if(!original)throw Error("Load the original ridge reference before inspecting rows.")
    if(!Number.isInteger(ordinal)||ordinal<0||ordinal>=rows)throw RangeError("Source ordinal is outside the ridge fixture.")
    return {ordinal,retained:slots(current)[ordinal]!==null,point:[...original[ordinal]]}
  }
  return {chart,slots,prepareLookup,inspect}
}

export function streamReferenceGrid(canvas,{filtered,retained}){
  const context=canvas.getContext("2d")
  if(!context)throw Error("Could not open the CPU source grid.")
  const {width,height}=canvas
  const image=context.createImageData(width,height)
  function pigment(hex){
    const rgb=parseInt(hex.slice(1),16)
    return [(rgb>>16)&255,(rgb>>8)&255,rgb&255,255]
  }
  const a=pigment(filtered),b=pigment(retained)
  return points=>{
    if(points.length!==width*height)throw Error("Source grid dimensions differ from the checked ridge reference.")
    points.forEach((point,ordinal)=>image.data.set(point?b:a,ordinal*4))
    context.putImageData(image,0,0)
  }
}
