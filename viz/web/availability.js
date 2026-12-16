const densePreviewFiles={
  scatter:"attractor",
  surface:"ridge",
  braid:"linked",
  spiral:"spiral",
  interference:"interference",
}
const canvasExamples={scatter:"petals",surface:"terrain",braid:"coil",spiral:"petals",interference:"field"}

export function clearAvailabilityPreview(plot){
  delete plot.dataset.availability
  plot.querySelector(".availability-preview")?.remove()
}

export function showAvailabilityPreview(plot,sample,examples,navigate,openReference){
  clearAvailabilityPreview(plot)
  plot.dataset.availability="preview"
  const panel=document.createElement("section")
  panel.className="availability-preview"
  panel.setAttribute("aria-label","WebGPU unavailable")
  const heading=document.createElement("h2")
  const file=densePreviewFiles[sample.name]
  const hosted=["http:","https:"].includes(location.protocol)
  const explanation=document.createElement("p")
  const showNoImage=()=>{
    heading.textContent="Live plot unavailable"
    explanation.textContent="Live rendering requires WebGPU. The checked source is available in the editor."
  }
  showNoImage()
  panel.append(heading,explanation)
  if(hosted&&file){
    const image=document.createElement("img")
    image.alt="Preview of "+sample.label
    image.onload=()=>{
      heading.textContent="Static preview"
      explanation.textContent="Live rendering requires WebGPU. This image shows the original example."
    }
    image.decoding="async"
    image.onerror=()=>{
      if(image.src.endsWith(".webp"))image.src="./preview/"+file+".png"
      else {image.remove();showNoImage()}
    }
    image.src="./preview/"+file+".webp"
    panel.append(image)
  }
  if(openReference){
    const button=document.createElement("button")
    button.id="openReferenceSample"
    button.className="action"
    button.type="button"
    button.textContent="Explore reference sample"
    button.onclick=openReference
    panel.append(button)
  }
  const example=examples.find(item=>item.name===canvasExamples[sample.name])
  if(example){
    const button=document.createElement("button")
    button.className="secondary"
    button.type="button"
    button.textContent="Open "+example.label+" in Canvas"
    button.onclick=()=>navigate(example)
    panel.append(button)
  }
  plot.append(panel)
}
