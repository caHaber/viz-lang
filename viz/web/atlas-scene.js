// RFC 7946 fixes longitude, latitude and optional ellipsoid height. This
// profile projects horizontal positions on the Atlas sphere and retains height
// for inspection and interchange.
export const atlasSceneFrame="OGC:CRS84"
export const atlasSceneBytes=1024*1024
const atlasScenePoints=1000
const sceneUnits="decimal degrees"
const atlasSceneKind=new Set(["observed","synthetic","unspecified"])
const isSceneObject=value=>value!==null&&typeof value==="object"&&!Array.isArray(value)

function sceneText(value,label,max,fallback=""){
  if(value===undefined)return fallback
  if(typeof value!=="string"||value.trim().length>max||!value.trim())
    throw Error(label+" must be text of 1–"+max+" characters.")
  return value.trim()
}

function checkSceneFrame(object,label){
  if(Object.hasOwn(object,"crs"))throw Error(label+" declares a legacy CRS. Re-export as RFC 7946 WGS 84 longitude and latitude.")
  if(Object.hasOwn(object,"frame")&&object.frame!==atlasSceneFrame)
    throw Error(label+" frame must be OGC:CRS84 (longitude, latitude).")
  if(Object.hasOwn(object,"units")&&object.units!==sceneUnits)
    throw Error(label+" units must be decimal degrees.")
}

function atlasSceneBounds(points){
  const longitudes=points.map(point=>point.lon).sort((a,b)=>a-b)
  // Drop the largest empty arc to fit points across ±180° without zooming
  // out to the whole world.
  let gap=-1,edge=0
  for(const [i,lon] of longitudes.entries()){
    const next=longitudes[i+1]??longitudes[0]+360
    if(next-lon>gap){gap=next-lon;edge=i}
  }
  const west=longitudes[(edge+1)%longitudes.length],east=longitudes[edge]
  const span=360-gap
  const latitudes=points.map(point=>point.lat)
  const south=Math.min(...latitudes),north=Math.max(...latitudes)
  return {west,east,south,north,span,center:[((west+span/2+540)%360)-180,(south+north)/2]}
}

export function checkAtlasScene(value,fileName){
  if(!isSceneObject(value))throw Error("Choose a GeoJSON Point, MultiPoint, Feature or FeatureCollection.")
  checkSceneFrame(value,"GeoJSON")
  const metadata=value.vizAtlas===undefined?{}:value.vizAtlas
  if(!isSceneObject(metadata))throw Error("vizAtlas metadata must be an object.")
  if(metadata.version!==undefined&&metadata.version!==1)throw Error("This Atlas accepts scene metadata version 1.")
  checkSceneFrame(metadata,"Atlas metadata")
  if(metadata.heightUnits!==undefined&&metadata.heightUnits!=="metres")
    throw Error("GeoJSON height units must be metres above the WGS 84 ellipsoid.")
  const title=sceneText(metadata.title,"Dataset title",100,fileName.replace(/\.(geo)?json$/i,"").slice(0,100)||"Local points")
  const provenance=sceneText(metadata.provenance,"Provenance",512)
  const dataKind=metadata.dataKind??"unspecified"
  if(!atlasSceneKind.has(dataKind))throw Error("Dataset kind must be observed, synthetic or unspecified.")
  const features=value.type==="FeatureCollection"?value.features
    :value.type==="Feature"?[value]:[{type:"Feature",geometry:value,properties:{}}]
  if(!Array.isArray(features)||!features.length)throw Error("The GeoJSON dataset must contain at least one point.")
  if(features.length>atlasScenePoints)throw Error("Atlas accepts up to "+atlasScenePoints+" points per dataset.")
  const records=[]
  const checkedFeatures=features.map((feature,index)=>{
    const label="Feature "+(index+1)
    if(!isSceneObject(feature)||feature.type!=="Feature")throw Error(label+" is not a GeoJSON Feature.")
    checkSceneFrame(feature,label)
    const {geometry,id}=feature
    if(!isSceneObject(geometry)||!["Point","MultiPoint"].includes(geometry.type))
      throw Error(label+" requires Point or MultiPoint geometry.")
    checkSceneFrame(geometry,label+" geometry")
    if(id!==undefined&&!(typeof id==="string"&&id.length<=160||Number.isFinite(id)))
      throw Error(label+" ID must be a number or text up to 160 characters.")
    const properties=feature.properties===null||feature.properties===undefined?{}:feature.properties
    if(!isSceneObject(properties))throw Error(label+" properties must be an object or null.")
    const name=sceneText(properties.name,label+" name",100,label)
    const type=sceneText(properties.type,label+" category",48,"Point")
    const description=sceneText(properties.description,label+" description",600)
    const multi=geometry.type==="MultiPoint"
    const positions=multi?geometry.coordinates:[geometry.coordinates]
    if(!Array.isArray(positions)||!positions.length)throw Error(label+" requires at least one position.")
    if(records.length+positions.length>atlasScenePoints)throw Error("Atlas accepts up to "+atlasScenePoints+" points per dataset.")
    const coordinates=positions.map((position,part)=>{
      if(!Array.isArray(position)||position.length<2||position.length>3||!position.every(Number.isFinite))
        throw Error(label+" position "+(part+1)+" requires [longitude, latitude] and optional height in metres.")
      const [lon,lat,height]=position
      if(Math.abs(lon)>180||Math.abs(lat)>90)
        throw Error(label+" position "+(part+1)+" is outside −180–180° longitude or −90–90° latitude.")
      records.push({id:"local-"+index+"-"+part,name:multi?name+" "+(part+1):name,
        type,lon,lat,height,note:description,sourceId:id,body:"Earth",frame:atlasSceneFrame})
      return position.slice()
    })
    const result={type:"Feature",geometry:{type:geometry.type,coordinates:multi?coordinates:coordinates[0]},
      properties:{name,type,...(description?{description}:{})}}
    if(id!==undefined)result.id=id
    return result
  })
  const collection={type:"FeatureCollection",vizAtlas:{version:1,frame:atlasSceneFrame,units:sceneUnits,
    heightUnits:"metres",title,dataKind,...(provenance?{provenance}:{})},features:checkedFeatures}
  if(new TextEncoder().encode(JSON.stringify(collection)).byteLength>atlasSceneBytes)
    throw Error("The normalized GeoJSON scene exceeds 1 MiB.")
  return {records,bounds:atlasSceneBounds(records),collection}
}
