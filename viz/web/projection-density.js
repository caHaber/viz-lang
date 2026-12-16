// Highlighting a cell only draws on the annotation canvas. The counts stay
// on the device until the user explicitly requests the three u32 words.
export function createProjectionControls({plot,changed=()=>{},onError,fractions}){
  const $=id=>document.getElementById("density-"+id)
  const toggle=document.getElementById("projection-density")
  const inputs=[$("column"),$("row")]
  const count=new Intl.NumberFormat("en-US")
  let pickerCanvas
  let view,resident,recipe,busy=false,pending=false,revision=0,inspection=null
  const active=()=>!!recipe&&view?.projection==="density"
  const valid=()=>inputs.every(input=>input.validity.valid)
  const cell=()=>inputs.map(input=>input.valueAsNumber)

  function invalidate(){
    revision++
    pending=false
    inspection=null
    if($("result").textContent)$("result").textContent=""
    $("inspect").disabled=busy||!valid()
  }
  function setCell([column,row]){
    inputs[0].value=column
    inputs[1].value=row
    invalidate()
    update()
    fractions.followCell(cell())
    changed()
  }
  fractions.connectDensity({
    get cell(){return active()&&valid()?cell():null},
    enableForLine(){
      if(!recipe||busy)return null
      if(!active()||!valid())enable(true)
      return active()&&valid()?cell():null
    },
    select(next){
      if(!active()||!valid()||busy||next.every((v,i)=>v===inputs[i].valueAsNumber))return
      view.setProjectionCell(next)
      inputs.forEach((el,i)=>{el.value=next[i]})
      invalidate()
      update()
    },
    comparing(show){$("plot").setAttribute("aria-pressed",String(show))},
  })
  function update(){
    const show=active()
    toggle.hidden=!recipe
    toggle.disabled=!recipe||busy
    toggle.setAttribute("aria-pressed",String(show))
    $("panel").hidden=!show
    if(!show)return
    const picking=view.projectionCellPicking
    $("pick").setAttribute("aria-pressed",String(picking))
    for(const el of [...inputs,$("pick")])el.disabled=busy
    $("inspect").disabled=busy||!valid()||pending
    $("brush").disabled=busy||!valid()
    $("plot").disabled=busy||!valid()
    $("guide").textContent=picking?
      "Tap the projection or use the arrow keys on the chart. Escape returns to brushing.":
      "Rows start at the bottom. Brush cell keeps the histogram slice. Only Inspect cell reads counts."
  }
  function attach(next,disabled=false){
    const live=next?.scene?.resident
    const nextRecipe=live?.projectionDensity
    if(next!==view||resident!==live){
      view=next
      resident=live
      recipe=nextRecipe
      invalidate()
      if(recipe){
        for(const input of inputs){
          input.max=String(recipe.side-1)
          input.value=String(Math.floor(recipe.side/2))
        }
        $("grid").textContent=recipe.side+" × "+recipe.side+" cells · 0–"+(recipe.side-1)
        $("read").textContent=recipe.cellInspectionBytes+" B per inspection"
      }
    }
    busy=disabled
    update()
  }
  function enable(enabled,initial=null){
    invalidate()
    try{
      view.setProjection(enabled?"density":"points")
      if(enabled){
        if(initial)inputs.forEach((input,i)=>{input.value=initial[i]})
        if(!valid())for(const input of inputs)input.value=Math.floor(recipe.side/2)
        view.setProjectionCell(cell())
      }else fractions.endLine()
      changed()
    }catch(error){onError(error)}
    update()
  }
  toggle.onclick=()=>enable(!active())
  $("plot").onclick=()=>{
    if(!active()||busy||!valid())return
    void fractions.showLine()
  }
  $("pick").onclick=()=>{
    if(!active()||busy)return
    view.setProjectionCellPicking(!view.projectionCellPicking)
    if(view.projectionCellPicking){
      pickerCanvas=plot.querySelector("canvas[tabindex]")
      pickerCanvas?.focus({preventScroll:true})
      pickerCanvas?.scrollIntoView({block:"nearest"})
    }
  }
  for(const input of inputs)input.addEventListener("input",()=>{
    if(!active()||busy)return
    invalidate()
    const next=valid()?cell():null
    view.setProjectionCell(next)
    fractions.followCell(next)
    update()
    changed()
  })
  $("brush").onclick=()=>{
    if(!active()||busy||!valid())return
    view.setProjectionCellPicking(false)
    view.brushProjectionCell(...cell())
  }
  $("inspect").onclick=async()=>{
    if(!active()||busy||pending||!valid())return
    const request=++revision
    const target=view
    inspection=null
    pending=true
    $("result").textContent="Reading cell counts…"
    update()
    try{
      const data=await target.inspectProjectionCell(...cell())
      if(request!==revision)return
      inspection=data
      if(!data){$("result").textContent="";return}
      const bounds=([lo,hi])=>"["+lo+", "+hi+(hi===1?"]":")")
      $("result").textContent="Cell ("+data.column+", "+data.row+") · "+count.format(data.selected)+
        " brushed of "+count.format(data.all)+" points · normalized x "+bounds(data.extent[0])+
        " · y "+bounds(data.extent[1])+" · "+data.bytes+" B read"
    }catch(error){
      if(request===revision)$("result").textContent=error.message
    }finally{
      if(request===revision){pending=false;update()}
      if(target===view)changed()
    }
  }
  return {
    attach,invalidate,
    get inspection(){return inspection},
    onProjectionCell:setCell,
    onProjectionCellPicking(enabled){
      update()
      if(!enabled){
        if(pickerCanvas===document.activeElement&&active()&&!busy){
          $("pick").focus({preventScroll:true})
          $("pick").scrollIntoView({block:"nearest"})
        }
        pickerCanvas=null
      }
    },
    // Public gallery links carry only an integer cell. They never request
    // readback, replay user brushes or expose local input.
    openFromURL(){
      const [raw,...extra]=new URLSearchParams(location.search).getAll("density")
      if(!recipe||!raw||extra.length||!/^\d{1,2},\d{1,2}$/.test(raw))return
      const initial=raw.split(",").map(Number)
      if(initial.every(n=>n<recipe.side))enable(true,initial)
    },
  }
}
