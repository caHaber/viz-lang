// All destinations come from the same generated gallery graph. A switch
// within a page keeps draft handles alive. Other apps get a fresh tab.
const {page,studies,routes,filters}=/*GUIDE*/null
const filePage=location.protocol==="file:"
const offline=filePage||location.pathname.endsWith(".html")
const adjacent=new URL("./",location.href).pathname
const galleryPaths=offline?[adjacent+"examples.html"]:["/examples","/examples.html"]
const hosts=/^viz-lang-(?:Architecture|Motion|Signal|Atlas|Buoys|Flow|Gauges|Instruments|Plan|Proved-GPU|Stream|Studio|Volume)\.html$/
const localHosts=new Set(["/architecture","/motion","/signal","/atlas","/buoys","/flow","/gauges","/instruments","/plan","/proof","/stream","/studio","/volume"])
const element=(tag,text)=>{
  const node=document.createElement(tag)
  if(text!=null)node.textContent=text
  return node
}
let dialog,title,list,source,announcement,trigger
function galleryContext(){
  const values=new URL(location.href).searchParams.getAll("gallery")
  if(filePage||values.length!==1||values[0].length>1800)return ""
  const params=new URLSearchParams(values[0]),checked=new URLSearchParams()
  const query=params.getAll("q")
  if(query.length===1&&query[0].trim()&&query[0].length<=120&&!/[\x00-\x1f\x7f]/.test(query[0]))
    checked.set("q",query[0])
  for(const key of ["topic","action"]){
    const choice=params.getAll(key)
    if(choice.length===1&&filters[key].includes(choice[0]))checked.set(key,choice[0])
  }
  return checked.toString()
}
function isGallery(url){return url.origin===location.origin&&galleryPaths.includes(url.pathname)}
function isStudy(url){
  if(url.origin!==location.origin)return false
  return offline?url.pathname.startsWith(adjacent)&&hosts.test(url.pathname.slice(adjacent.length)):localHosts.has(url.pathname)
}
function setGalleryFilters(url,context){
  const values=new URLSearchParams(context)
  for(const key of ["q","topic","action"]){
    if(values.has(key))url.searchParams.set(key,values.get(key))
    else url.searchParams.delete(key)
  }
}

function applyGalleryLinks(){
  const context=galleryContext()
  for(const link of document.querySelectorAll("header a[href]")){
    const url=new URL(link.href)
    if(!isGallery(url)||(!context&&!link.dataset.galleryContext))continue
    setGalleryFilters(url,context)
    if(link.href!==url.href)link.href=url.href
    if(context)link.dataset.galleryContext="true"
    else delete link.dataset.galleryContext
  }
}
if(!filePage){
  const header=document.querySelector("header")
  if(header)new MutationObserver(applyGalleryLinks).observe(header,{subtree:true,childList:true,attributes:true,attributeFilter:["href"]})
  applyGalleryLinks()
  addEventListener("pageshow",applyGalleryLinks)
  addEventListener("popstate",applyGalleryLinks)
  document.addEventListener("click",event=>{
    const context=galleryContext(),link=event.target.closest?.("a[href]")
    if(!context||!link||event.defaultPrevented)return
    const url=new URL(link.href)
    if(!isStudy(url)||url.searchParams.get("gallery")===context)return
    const original=link.getAttribute("href")
    url.searchParams.set("gallery",context)
    link.href=url.href
    setTimeout(()=>{
      if(link.href===url.href)link.setAttribute("href",original)
    },0)
  })
}

function controls(){
  dialog=element("dialog")
  dialog.id="relatedStudiesDialog"
  dialog.setAttribute("aria-labelledby","relatedStudiesTitle")
  const heading=element("div")
  title=element("h2","Related studies")
  title.id="relatedStudiesTitle"
  const close=element("button","Close")
  close.type="button"
  close.autofocus=true
  close.onclick=()=>dialog.close()
  heading.append(title,close)
  source=element("p")
  list=element("ul")
  dialog.append(heading,source,list)
  document.body.append(dialog)
}
function context(trigger){
  const hash=location.hash.slice(1)
  if(page!=="studio")return Object.hasOwn(studies,hash)?hash:""
  const id=trigger.closest("#compareDialog")?"compareStudy":"mobileMenu"
  return document.getElementById(id).value
}
function activeHeading(){
  const compare=document.getElementById("compareDialog")
  if(compare?.open){
    if(compare.getAttribute("aria-busy")==="true")return null
    return compare.querySelector("#compareTitle")
  }
  return [...document.querySelectorAll("main h1")].find(heading=>heading.getClientRects().length)
}
function navigateStudy(target,name){
  const previous=activeHeading(),oldText=previous?.textContent
  const oldURL=location.href,invoker=trigger
  dialog.close()
  const activeBefore=document.activeElement
  if(!announcement){
    announcement=element("p")
    announcement.className="studies-announcement"
    announcement.setAttribute("role","status")
    document.body.append(announcement)
  }
  announcement.textContent="Opening "+name
  function focusDestination(force=false){
    const arrived=new URL(location.href)
    if(page==="volume"&&!target.hash&&arrived.hash==="#plume")arrived.hash=""
    if(arrived.href!==target.href)return false
    const heading=activeHeading()
    if(!heading||(!force&&heading===previous&&heading.textContent===oldText))return false
    const focus=document.activeElement
    if(focus!==activeBefore&&focus!==invoker&&focus!==document.body&&focus?.id!=="compareClose")return true
    heading.tabIndex=-1
    heading.focus()
    return true
  }
  let timer
  function stopWatching(){
    observer.disconnect()
    clearTimeout(timer)
  }
  const observer=new MutationObserver(()=>{
    if(focusDestination())stopWatching()
  })
  for(const heading of document.querySelectorAll("main h1,#compareTitle"))
    observer.observe(heading,{childList:true,subtree:true,characterData:true})
  const comparison=document.getElementById("compareDialog")
  if(comparison)observer.observe(comparison,{attributes:true,attributeFilter:["open","aria-busy"]})
  // Use the site's scene routers so existing local draft state stays in memory.
  history.pushState(null,"",target)
  window.dispatchEvent(new HashChangeEvent("hashchange",{oldURL,newURL:location.href}))
  if(focusDestination())stopWatching()
  else timer=setTimeout(()=>{
    stopWatching()
    focusDestination(true)
  },4000)
}

function item({route,offline:relative,title,description},index){
  const link=element("a")
  const [app]=route.slice(1).split("#")
  const same=app===page
  const target=new URL(offline?relative:route,location.href)
  const filters=galleryContext()
  if(filters)target.searchParams.set("gallery",filters)
  if(same){
    target.pathname=location.pathname
    link.addEventListener("click",event=>{
      if(event.button||event.metaKey||event.shiftKey||event.ctrlKey||event.altKey)return
      event.preventDefault()
      navigateStudy(target,title)
    })
  }else{
    link.target="_blank"
    link.rel="noopener noreferrer"
  }
  link.href=target.href
  const name=element("strong",title)
  name.id="related-study-name-"+index
  const arrow=element("span",same?"→":"↗")
  arrow.setAttribute("aria-hidden","true")
  const detail=element("span",description)
  detail.id="related-study-description-"+index
  if(!same){
    const tab=element("span","Opens in a new tab")
    tab.className="studies-announcement"
    detail.append(" ",tab)
  }
  link.setAttribute("aria-labelledby",name.id)
  link.setAttribute("aria-describedby",detail.id)
  link.append(name,arrow,detail)
  const row=element("li")
  row.append(link)
  return row
}

function show(event){
  trigger=event.currentTarget
  const key=context(trigger)
  const current=Object.hasOwn(studies,key)?studies[key]:null
  const [from,links]=current??studies.summary??studies[""]
  if(!dialog)controls()
  source.textContent=current?"From "+from:"Explore the public examples"
  list.replaceChildren(...links.map((id,index)=>item(routes[id],index)))
  dialog.showModal()
  dialog.scrollTop=0
}
for(const trigger of document.querySelectorAll("[data-related-studies]")){
  trigger.addEventListener("click",show)
}
