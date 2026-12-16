// Only link a mark while row identity still agrees with the checked, bundled
// catalogue. A private table, filtered source or field preview has no such map.
export function lunarStudyLinks(locationChanged){
  const panel=document.getElementById("lunarLinks")
  const select=document.getElementById("lunarFeature")
  const atlas=document.getElementById("lunarAtlas")
  const source=document.getElementById("lunarSource")
  const base=location.pathname.endsWith(".html")||location.protocol==="file:"?"./viz-lang-Atlas.html":"/atlas"
  let active
  function hide(){
    active=null
    panel.hidden=true
    source.removeAttribute("href")
    atlas.removeAttribute("href")
  }
  function choose(index,update){
    const {table,features}=active.catalogue
    const id=table.feature_ids[index]
    const feature=features.find(f=>f.id===id)
    if(!feature)return
    select.value=id
    atlas.href=base+"?feature="+encodeURIComponent(id)+"#moon"
    atlas.textContent="Locate "+feature.name+" in Atlas ↗"
    source.href=feature.source_url
    source.textContent=feature.id.startsWith("usgs-")?"USGS record ↗":"NASA record ↗"
    const url=new URL(location.href)
    if(update&&url.hash==="#"+table.chart){
      url.searchParams.set("feature",id)
      if(url.href!==location.href){
        history.replaceState(null,"",url)
        locationChanged()
      }
    }
  }
  function show(doc,result,view){
    hide()
    const {sample}=doc
    if(!sample.catalogue||doc.changed||result.source!==sample.source||result.data!==doc.originalData||
       result.arrow||result.preview||result.hidden.size)return
    const catalogue=sample.catalogue()
    const {table,features}=catalogue
    if(table.chart!==sample.name||table.rows.length!==view.scene?.hits?.length)return
    active={catalogue,view}
    panel.hidden=false
    select.replaceChildren(...features.map(f=>new Option(f.name,f.id)))
    const query=new URL(location.href).searchParams.getAll("feature")
    const index=query.length===1?table.feature_ids.indexOf(query[0]):-1
    if(query.length&&index<0){
      const url=new URL(location.href)
      url.searchParams.delete("feature")
      history.replaceState(null,"",url)
      locationChanged()
    }
    choose(Math.max(0,index),false)
    if(index>=0)view.inspectMark(index)
  }
  select.onchange=()=>{
    if(!active)return
    const index=active.catalogue.table.feature_ids.indexOf(select.value)
    if(index>=0&&active.view.inspectMark(index))choose(index,true)
  }
  function pick(hit){
    if(active&&hit)choose(hit.index,true)
  }
  return {hide,show,pick}
}
