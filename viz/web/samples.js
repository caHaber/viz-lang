import {publicFlightScenes,publicFlightStudies,flightObservations} from "./instruments-scene.js"
// build.mjs embeds the same source files and measurements used by Cargo and viz.
export const studioCatalogue=/*STUDIO_CATALOGUE*/null
const examplePrograms=/*EXAMPLES*/{}
const irisRows=/*IRIS*/[]
export const publicIrisRows=()=>irisRows
export const irisSpecimenKey=index=>"Iris-"+String(index+1).padStart(3,"0")
export function stationDemo(){
  const fixture=/*STATION_FIXTURE*/null
  return {name:"station_shift",title:"Across the coast",
    provenance:"Synthetic morning and afternoon temperatures at 24 coastal stations. Keys link each station across reordered tables.",
    source:examplePrograms.multiview,fixture_json:JSON.stringify(fixture)}
}
export function comparisonDemo(){
  const side=(chart,x,y)=>({chart,key:"specimen",group:"species",rows:irisRows.map((row,i)=>({
    specimen:irisSpecimenKey(i),species:row.species,length:row[x],width:row[y]
  }))})
  const left=side("sepals","sepal","sepal_width"),right=side("petals","petal","petal_width")
  right.rows.reverse()
  return {title:"One flower, two measurements",
    provenance:"Fisher’s Iris · UCI, CC BY 4.0. Local specimen IDs follow source row order. The petal table is reversed.",
    source:examplePrograms.paired,spec:{left,right,shared:[true,true]}}
}

export const samples = (() => {
  const iris = irisRows
  const source = examplePrograms
  const values = (n, fn) => Array.from({length:n}, (_,i)=>fn(i))
  const grid = (n, step) => values(n, i=>values(n, j=>[
    (i-(n-1)/2)*step, (j-(n-1)/2)*step
  ])).flat()
  const wave = values(101, i=>{
    const x=i/10
    const y=+(Math.sin(2*x)*.86+.14*Math.sin(4*x)).toFixed(4)
    return [x,i>=52&&i<=55 ? null : y]
  })
  // Generate only on first use. A Float32Array keeps 100k records off the
  // JSON and text-editor paths, including when the user edits the chart.
  function voltageTrace(){
    const count=100_000,values=new Float32Array(2*count)
    for(let i=0;i<count;i++){
      values[2*i]=i
      values[2*i+1]=Math.sin(i*.00056)*2.3+Math.cos(i*.00131)+.42*Math.sin(i*.093)+.16*Math.cos(i*.223)
    }
    for(const [i,amplitude] of [[3123,8.7],[59237,-9.4],[84567,7.6]])values[2*i+1]=amplitude
    return {columns:["sample","signal"],values,fields:{sample:{unit:"sample"},signal:{unit:"mV"}},
      recipe:"Synthetic signal in mV at integer i from 0 to 99999, rounded to f32. 2.3 sin(0.00056 i) + cos(0.00131 i) + 0.42 sin(0.093 i) + 0.16 cos(0.223 i). Override samples 3123, 59237 and 84567 with 8.7, −9.4 and 7.6 mV. Two intervals are excluded by the chart predicate."}
  }
  function tideLevel(i,hour=i/3600,tidal=Math.sin((hour-2)*Math.PI*2/12.42)){
    return 1.6+.94*tidal+.19*Math.sin((hour+1)*Math.PI/12)+.028*Math.sin(.031*i)
  }
  function tideWatch(){
    const values=new Float32Array(86400*4)
    for(let i=0;i<86400;i++){
      const hour=i/3600
      const tidal=Math.sin((hour-2)*Math.PI*2/12.42)
      const level=tideLevel(i,hour,tidal)
      const width=.13+.21*tidal**2+.038*Math.cos(.0018*i)
      const k=i*4
      values[k]=hour
      values[k+1]=level+(i===19647?.88:0)
      values[k+2]=level-width-(i===38243?.93:0)
      values[k+3]=values[k+1]+width+(i===62571?1.12:0)
    }
    return {columns:["hour","level","lower","upper"],values,
      fields:{hour:{unit:"h"},level:{unit:"m"},lower:{unit:"m"},upper:{unit:"m"}},
      recipe:"Synthetic tide at second i. h=i/3600, t=sin((h−2)×2π/12.42), level=1.6+0.94t+0.19sin((h+1)π/12)+0.028sin(0.031i), width=0.13+0.21t²+0.038cos(0.0018i). Add 0.88 m to the centre at i=19647. Lower is the original level minus width with a 0.93 m dip at i=38243. Upper is the f32 centre plus width with a 1.12 m spike at i=62571. Each column is stored as f32."}
  }
  const stations=["Cape","Harbor","Inlet","Estuary"]
  const stationReadings=values(60,i=>stations.map((station,j)=>{
    const mean=1.45*Math.sin(.125*i+.45*j)+.48*Math.sin(.29*i+.7*j)+.3*j
    const radius=.19+.43*(.5+.5*Math.sin(.24*i-.55*j))
    const mv=n=>+n.toFixed(3)
    return [station,i,mv(mean),i===14+7*j?null:mv(mean-radius),mv(mean+radius)]
  })).flat()
  const distribution = values(4,i=>[
    i,iris.filter(row=>Math.floor(row.sepal-4)===i).length
  ])
  return [
    {name:"summary",kind:"interval",label:"Mean ± SD",rows:iris,
      source:source.summary,
      info:"Each dot marks the average petal length of 50 flowers. Whiskers extend one sample standard deviation in each direction."},
    {name:"extrema",kind:"interval",label:"Petal range",rows:iris,source:source.extrema,
      info:"Fisher’s Iris · UCI, CC BY 4.0. The ends show the shortest and longest petals among 50 flowers of each species. Each dot is halfway between the two extremes."},
    {name:"mean_error",kind:"interval",label:"Mean ± SE",rows:iris,source:source.mean_error,
      info:"Fisher’s Iris · UCI, CC BY 4.0. Each whisker spans one standard error of the sample mean, calculated as sample SD divided by the square root of the species count. Compare with Mean ± SD."},
    {name:"iris_scores",kind:"scatter",label:"Iris scores",rows:iris,source:source.iris_scores,
      info:"Fisher’s Iris · UCI, CC BY 4.0. Subtract each length’s mean across all 150 flowers and divide by its sample standard deviation. The reference values stay fixed when you hide a species."},
    {name:"calibration",kind:"line",label:"Sensor limits",source:source.calibration,
      rows:values(241,i=>[i,+(2.5+2.57*Math.sin(i/20)+.39*Math.cos(i/5)).toFixed(5)]),
      info:"Synthetic voltage samples, one per second. The dial covers −20 to 80 °C between 0.5 and 4.5 V. Hide the dial to see how far the linear estimate extends beyond that range."},
    {name:"faceted_bands",kind:"line",label:"Station bands",source:source.faceted_bands,rows:stationReadings,
      info:"Four synthetic voltage traces on matching scales. The shaded limits are supplied with each reading. Each station has one missing lower bound, which breaks both the line and the band."},
    {name:"envelope",kind:"line",label:"Sensor trace",typed:voltageTrace,source:source.envelope,rows:[],
      info:"100,000 synthetic voltage samples. The trace keeps both ends of each run and the low and high points in each bucket. Two gaps and three single-sample spikes remain visible. Change the budget in Source."},
    {name:"tide_watch",kind:"line",label:"Tide gauge bounds",typed:tideWatch,source:source.tide_watch,rows:[],
      info:"86,400 synthetic readings, one per second. The line and shaded range share the same retained rows. Look for a level spike near 05:27, a dip in the lower bound near 10:37 and a wider upper bound near 17:23. Two gaps interrupt recording."},
    {name:"tide_window",kind:"line",label:"The gauge went quiet",source:source.tide_window,
      rows:values(31,i=>[i*3,i>=10&&i<15?null:Math.fround(tideLevel(23400+i*180))]),
      info:"From 06:30 to 08:00, every third minute of the synthetic day at the tide gauge. The instrument was offline from 07:00 until 07:15. Step through five missing readings, then follow the falling level past the 2 m reference."},
    {name:"percentiles",kind:"scatter",label:"Petal percentiles",rows:iris,source:source.percentiles,
      info:"Fisher’s Iris · UCI, CC BY 4.0. Compare the 10th, 50th and 90th percentiles in centimetres. In Edit, change a probability to explore the same sorted measurements."},
    {name:"quartiles",kind:"bar",label:"Iris quartiles",rows:iris,source:source.quartiles,
      info:"Petal lengths in centimetres from Fisher’s Iris data. Toggle a percentile to compare the other two across species."},
    {name:"polar",kind:"scatter",label:"Seasonal rose",rows:values(365,i=>[i/365]),source:source.polar,
      info:"Each point is a day in a synthetic annual cycle. Compare the four peaks with the unit circle or isolate either series."},
    {name:"normalize",kind:"surface",label:"Normalized terrain",rows:/*NORMALIZED*/[],source:source.normalize,spatial:true,
      info:"A synthetic 49 × 49 elevation grid. Change the divisor in normalize.viz and inspect the resulting height range."},
    {name:"trajectory",kind:"line3d",label:"Orbital ribbon",rows:values(361,i=>[i/360]),source:source.trajectory,spatial:true,
      info:"Two synthetic paths twist around a circle. Orbit the view and toggle either edge to trace the crossings. Coordinates are dimensionless."},
    {name:"means",kind:"bar",label:"Grouped bars",rows:iris,
      info:"Mean sepal and petal length for 50 flowers of each iris species. Select a series to hide it.",
      source:`pub chart means(
    species: String,
    sepal: f64, petal: f64
) {
    title "Iris lengths";
    axes "Species", "Length (cm)";
    missing reject;
    compute gpu;

    data rows
        |> group_by(species)
        |> summarize(
            s = mean(sepal),
            p = mean(petal)
        )
        |> arrange(p);

    bar(group_index, s) as "Sepals";
    bar(group_index, p) as "Petals";
}`},
    {name:"profile",kind:"line",label:"Line",rows:wave,source:source.profile,
      info:"Two functions of the same signal. Four omitted observations leave a gap in each path."},
    {name:"area_plot",kind:"area",label:"Area",rows:values(121,i=>[(i-60)/10]),
      info:"Two peaks meet at equal height. Each fill extends to zero.",
      source:`pub chart area_plot(x: f64) {
    title "Overlapping peaks";
    axes "X", "Height";
    missing reject;

    area(x, bell(x + 1.0)) as "West";
    area(x, bell(x - 1.0)) as "East";
}

fn bell(t: f64) -> f64 {
    1.0 / (1.0 + t*t)
}`},
    {name:"petals",kind:"scatter",label:"Scatter",rows:iris,
      info:"Petal dimensions for 150 flowers. Select a species to compare the other two.",
      source:`pub chart petals(
    petal: f64,
    petal_width: f64,
    species: String
) {
    title "Petal dimensions";
    axes "Length (cm)", "Width (cm)";
    missing reject;

    rows |> filter(species == "setosa")
         |> scatter(petal, petal_width)
            as "Setosa";
    rows |> filter(species == "versicolor")
         |> scatter(petal, petal_width)
            as "Versicolor";
    rows |> filter(species == "virginica")
         |> scatter(petal, petal_width)
            as "Virginica";
}`},
    {name:"lengths",kind:"histogram",label:"Histogram",rows:iris,
      info:"Petal lengths across three species. Change the bin count to compare the shapes.",
      source:`pub chart lengths(petal: f64) {
    title "Petal length distribution";
    axes "Length (cm)", "Flowers";
    missing reject;
    bins 16;

    rows |> histogram(petal)
            as "Count";
}`},
    {name:"field",kind:"heatmap",label:"Heatmap",rows:grid(19,1),
      info:"Four color bands encode the distance of each point from the origin.",
      source:`pub chart field(x: f64, y: f64) {
    title "Radial distance";
    axes "X", "Y", "Distance";
    missing reject;

    rows
        |> mutate(r = sqrt(x*x + y*y))
        |> heatmap(x, y, r)
            as "Radius";
}`},
    {name:"shares",kind:"donut",label:"Donut",rows:distribution,
      categories:["4–5","5–6","6–7","7–8"],
      info:"Counts of iris sepal lengths in centimetres. Each bin includes its lower endpoint and excludes its upper endpoint.",
      source:`pub chart shares(
    band: f64, count: f64
) {
    title "Sepal length groups";
    axes "Interval", "Flowers";
    missing reject;

    rows |> donut(band, count)
            as "Count";
}`},
    {name:"terrain",kind:"surface",label:"Surface",source:source.terrain,rows:grid(49,.125),spatial:true,
      info:"viz-lang calculates the height at each coordinate of a 49 × 49 grid."},
    {name:"flowers",kind:"scatter3d",label:"Scatter 3D",source:source.flowers,rows:iris,spatial:true,
      info:"Three species measured in centimetres. Rotate to compare sepal and petal length with petal width."},
    {name:"coil",kind:"line3d",label:"Line 3D",spatial:true,rows:values(241,i=>{
      const t=i*Math.PI/30
      return [+Math.sin(t).toFixed(5),+Math.cos(t).toFixed(5),i/240]
    }),info:"A widening spiral sampled over four rotations.",source:`pub chart coil(
    x: f64, y: f64, t: f64
) {
    title "Conical helix";
    axes "X", "Y", "Time";
    missing reject;

    rows
        |> mutate(r = 0.3 + t)
        |> line3d(x*r, y*r, t)
            as "Path";
}`},
    {name:"multiplication",kind:"bar3d",label:"Bars 3D",rows:grid(9,1),spatial:true,
      info:"Positive products rise above zero. Negative products extend below it.",
      source:`pub chart multiplication(
    x: f64, y: f64
) {
    title "Signed products";
    axes "X", "Y", "Product";
    missing reject;

    rows |> bar3d(x, y, x*y)
            as "x × y";
}`},
  ]
})()

// Open the very same checked chart definitions returned by the headless
// compiler. The sample supplies parameters, never another chart definition.
export function denseExamples(library) {
  function example(name,label,info,rows) {
    const def=library.definitions.find(d=>d.module==="charts" && d.name===name)
    if(!def)throw Error("Missing standard chart "+name)
    return {name,label,kind:def.mark,spatial:["scatter3d","surface"].includes(def.mark),
      info,source:def.linked_source,dense:rows,definition:def,rows:[]}
  }
  return [
    example("braid","Braided field","A torus knot woven from synthetic filaments. Drag the 3D view to turn it. Brush the projection or the height distribution to isolate the same points in all three views.",1048576),
    example("spiral","Spiral arms","A synthetic four-arm disk in relative units. Brush a region, then narrow the height slice to separate the thin outer arms from the core.",262144),
    example("interference","Interference","Two synthetic radial waves meet on a square grid. Rotate to trace the ridges or change the source spacing in interference_height.",65536),
    example("surface","Ridge study","A synthetic ridge cut by a winding channel. The regular grid spans 8 km in each horizontal direction. Elevation is in metres.",262144),
    example("scatter","Attractor","A million iterations of a nonlinear map. Dense patterns appear where the orbit repeatedly visits the same region.",1048576)
  ]
}

// Small, deterministic fixtures for the remaining chart definitions.
// A standard example always opens the closure returned by the compiler.
// Keep chart names distinct from the editable application sample routes.
export function standardExamples(library) {
  const sequence=(n,make)=>Array.from({length:n},(_,i)=>make(i))
  const grid=(n,make)=>sequence(n*n,i=>make(i%n-(n-1)/2,Math.floor(i/n)-(n-1)/2))
  const fixtures={
    flow_map:["Feedback loop","A synthetic editing workflow. A rejected draft returns for another edit. Follow the orange feedback link.",
      ()=>[[0,1,1],[1,2,1],[2,3,1],[2,4,1],[4,1,1]],["Read","Edit","Check","Apply","Revise"]],
    row_flow:["Filter balance","A synthetic table of 100 rows. Ribbon widths show how many rows reach each branch.",
      ()=>[[0,1,72],[0,2,28],[1,3,48],[1,4,24]],["All rows","Retained","Excluded","Selected","Outside"]],
    dependency_matrix:["Module calls","Synthetic direct calls from the module on each row to the module in each column. A diagonal cell is an internal dependency.",
      ()=>[[0,1,3],[0,2,7],[1,1,2],[1,2,4],[2,2,1],[3,1,2],[3,2,5]],["Chart","Stats","Math","Flow"]],
    brush_fraction:["Selected fraction","The western half of a synthetic ridge, including the centre column. Each dot shows its share of one elevation bin. The reference chart omits empty bins.",
      ()=>/*FRACTION*/[]],
    profile:["Tide gauge","Simulated water height in metres over 48 hours. A missing reading interrupts the curve.",
      ()=>sequence(193,i=>[i/4,i===92?null:1.1*Math.sin(i*Math.PI/24.84)+.31*Math.cos(i*Math.PI/48)])],
    area:["Solar output","A synthetic day of solar generation. Hours run from midnight to midnight, power is in kilowatts.",
      ()=>sequence(97,i=>[i/4,Math.max(0,Math.sin((i-24)*Math.PI/48))*(4-.9*Math.exp(-((i-52)**2)/18))])],
    bars:["Monthly change","Synthetic temperature departures in °C. Compare each month with the zero baseline.",
      ()=>[-1.2,-.8,.3,.9,1.4,.4,.8,1.6,.2,-.4,-.9,-1.5].map((v,i)=>[i+1,v])],
    histogram:["Two populations","Two synthetic distributions in relative units. Adjust the bin count in Edit to reveal the smaller mode.",
      ()=>sequence(720,i=>[(i%3?1:4.8)+(.6+.3*(i%3))*Math.sqrt(-2*Math.log((i+.5)/720))*Math.cos(2.4*i)])],
    heatmap:["Crossing waves","Two orthogonal wave patterns sampled on a 25 × 25 grid. Coordinates and amplitude are dimensionless.",
      ()=>grid(25,(x,y)=>[x,y,Math.sin(x*.47)*Math.cos(y*.47)])],
    proportions:["Day budget","A synthetic 24-hour day. Each sector represents hours in an activity.",
      ()=>[8,7,4,3,2].map((v,i)=>[i,v]),["Sleep","Work","Leisure","Meals","Travel"]],
    interval:["Sensor spread","Three synthetic sensors, each with 64 observations in millimetres. Compare sample standard deviation with mean offset.",
      ()=>sequence(192,i=>[["A","B","C"][i%3],1+(i%3)*.54+Math.sin(i*2.74)*(.21+.2*(i%3))])],
    path:["Torus knot","Follow a continuous synthetic knot over one turn. Positions are in relative units.",
      ()=>sequence(501,i=>{const t=i*Math.PI/250,r=2+Math.cos(3*t);return [r*Math.cos(2*t),r*Math.sin(2*t),Math.sin(3*t)]})],
    cloud:["Fibonacci sphere","A synthetic unit sphere sampled at equal height intervals and successive golden angles.",
      ()=>sequence(1600,i=>{const z=(i+.5)/800-1,r=Math.sqrt(1-z*z),a=i*Math.PI*(3-Math.sqrt(5));return [r*Math.cos(a),r*Math.sin(a),z]})],
    columns:["Radial pulse","Rotate a grid of 121 synthetic columns. Height follows a damped radial wave in relative units.",
      ()=>grid(11,(x,y)=>{const d=Math.hypot(x,y);return [x,y,Math.cos(1.48*d)/(1+d*.32)]})],
    polar:["Sunflower","Each synthetic seed advances by the golden angle. The polar transform runs in the checked library.",
      ()=>sequence(987,i=>[i*(3-Math.sqrt(5))/2,Math.sqrt((i+.5)/987)])],
  }
  return Object.entries(fixtures).map(([name,[label,info,make,categories]])=>{
    const def=library.definitions.find(d=>d.module==="charts"&&d.name===name)
    if(!def)throw Error("Missing standard chart "+name)
    let rows
    return {name:"std_"+name,label,info,kind:def.mark,definition:def,standard:true,
      referenceDomains:name==="brush_fraction"?[[0,1],[0,1]]:undefined,
      spatial:["scatter3d","line3d","bar3d"].includes(def.mark),source:def.linked_source,get rows(){return rows??=make()},categories}
  })
}

// Leave multi-chart projects intact in the bundle. The compiler resolves
// the requested source closure the first time a chart actually opens.
export function projectExamples(runtime){
  let lunar,catalogues
  function lunarStudy(name,label,info,collection){
    const catalogue=()=> (catalogues??=runtime.lunarCatalogues(...(/*LUNAR_CATALOGUES*/null)))[collection]
    const sample=project("lunar",name,"scatter",label,info,()=>catalogue().table.rows)
    sample.catalogue=catalogue
    return sample
  }
  const orbit=()=>lunar??=runtime.orbit(0,{path:513})
  const flights=publicFlightScenes()
  const latencyRows=/*LATENCY*/[]
  function flightStudy(which,kind,info){
    const {chart,title}=publicFlightStudies[which]
    let scene
    const raw=flights[which]
    const {provenance}=JSON.parse(raw)
    const flight=()=>scene??=runtime.flightScene(raw)
    const sample=project(chart,chart,kind,title,info+" "+provenance.source+" · "+provenance.license,
      ()=>flight().project(chart).rows)
    sample.flight={which,scene:flight}
    return sample
  }
  let transect
  function flightNote(field,title,info){
    const flight=()=>transect??=runtime.flightScene(flights.coastal)
    const sample=project("flight-notes","coastal_"+field,"line",title,info+
      " Synthetic coastal flight · CC0. Select a point with a tap or press Enter after moving with the arrow keys.",
      ()=>flightObservations(flight()).map(row=>[row.t,row[field]]))
    sample.flight={which:"coastal",scene:flight,annotated:true}
    return sample
  }
  function flowStudy(){
    let base
    const defaultProfile=()=>base??=runtime.flowProfile({field:"gyre",phase:0,steps:400,
      seed:{kind:"halton",count:1152},selected_seed:36})
    const sample=project("flow_speed","flow_speed","line","Particle speed",
      "Synthetic velocity field. Instantaneous speed along a checked scalar trajectory, sampled every 0.025 seconds.",
      ()=>defaultProfile().rows)
    sample.flow={defaultProfile}
    return sample
  }
  function ridgeStudy(axis,name,label){
    let base
    const profile=(ordinal,expected_grid,footprint)=>runtime.ridgeProfile({axis,ordinal,expected_grid,footprint})
    const defaultProfile=()=>base??=profile(101)
    const sample=project("ridge-profile",name,"line",label,
      "Synthetic folded ridge · local ENU. The transect crosses 49 original survey points at 125 m intervals. Elevations in centimetres are plotted in metres.",
      ()=>defaultProfile().rows)
    sample.ridge={axis,profile,defaultProfile}
    return sample
  }
  function volumeStudy(scene,chart,label,info){
    let base
    const defaultProfile=()=>base??=runtime.volumeProfile(scene)
    const sample=project(chart,chart,"line",label,info,()=>defaultProfile().rows)
    sample.volume={scene,defaultProfile,profile:(axis,voxel,grid)=>runtime.volumeProfile(scene,axis,voxel,grid)}
    return sample
  }
  function project(file,name,kind,label,info,table){
    let source,rows
    return {name,kind,label,info,project:true,spatial:kind==="line3d",
      get source(){return source??=runtime.compiler.closure(examplePrograms[file],name).source},
      get rows(){return rows??=table()}}
  }
  return [
    project("observatory","iris_row","scatter","Sepals and petals",
      "Fisher’s Iris · UCI, CC BY 4.0. Sepal and petal lengths in centimetres. The Observatory example excludes nonpositive petal lengths.",
      ()=>irisRows.map(row=>[row.sepal,row.petal])),
    project("observatory","iris_summary","bar","Species means",
      "Fisher’s Iris · UCI, CC BY 4.0. The Observatory chart groups by species before computing mean petal length in centimetres.",
      ()=>irisRows.map(row=>[row.species,row.petal])),
    project("latency","latency","line","Capped latency",
      "Synthetic service latency in milliseconds. The chart checks each input and caps at one second. This editable draft uses runtime checks.",
      ()=>latencyRows),
    project("latency_classes","latency_classes","bar","Latency bands",
      "Synthetic service latency in milliseconds. Clip the input to [0, 1000] and assign a 100 ms band from 1 to 10. The last band includes the 1000 ms endpoint.",
      ()=>latencyRows),
    ridgeStudy(0,"ridge_east","East across the ridge"),
    ridgeStudy(1,"ridge_north","North across the ridge"),
    flowStudy(),
    volumeStudy("plume","plume_profile","Thermal plume profile",
      "Synthetic temperature anomaly along a checked plume column. Position is in metres and value is in kelvin anomaly."),
    volumeStudy("strata","shelf_profile","Shelf thermocline profile",
      "Temperature along a checked column of the independently authored synthetic shelf grid. Position is in metres and value is in degrees Celsius."),
    lunarStudy("lunar_features","Lunar diameters",
      "USGS Gazetteer · IAU/LOLA 2011. Centre latitude in degrees and feature diameter in kilometres. Choose a record to locate its centre in Atlas.","gazetteer"),
    lunarStudy("apollo_sites","Apollo sites",
      "NASA NSSDC · Lunar Module positions in the Mean Earth/Polar Axis frame, DE421. East longitude and planetocentric latitude in degrees.","apollo"),
    flightNote("height","Height above origin","Highest and lowest observations above the fictional ENU origin in metres. Smoothstep eases the selection."),
    flightNote("airspeed","True airspeed","Fastest observation in metres per second. The selection moves linearly."),
    flightStudy("coastal","line",
      "Compare true airspeed and wind speed over elapsed time. The selected record gives height in metres above the fictional coastal ENU origin."),
    flightStudy("basin","line3d",
      "Local East, North and Up in metres from the fictional basin origin. The authored North, East, Down positions convert to [East, North, −Down]."),
    project("orbits","altitude","line","Ascent profile",
      "The fictional Atlas ascent reaches 400 km in nine minutes. Time and height are illustrative.",
      ()=>Array.from({length:181},(_,i)=>[i/20,i/180])),
    project("orbits","lunar_range","line","Lunar distance",
      "One model period from Atlas, in elapsed days and kilometres between centres. This mean ellipse is for teaching.",
      ()=>orbit().path.map((p,i,all)=>[orbit().period_days*i/(all.length-1),Math.hypot(...p)])),
    project("orbit_depth","orbit_depth","line","Projection loss",
      "Orthographic projection onto the XY plane hides one dimension. Compare the model’s full 3D Earth–Moon distance with the length of its XY projection over one idealized orbit.",
      ()=>orbit().path.map((point,i,all)=>[orbit().period_days*i/(all.length-1),...point])),
    project("orbits","orbit_path","line3d","Lunar ellipse",
      "Atlas model positions relative to Earth’s centre, in kilometres. Rotate the teaching ellipse to inspect its inclination.",
      ()=>orbit().path),
  ]
}
