// build.mjs embeds the same source files and measurements used by Cargo and viz.
export const samples = (() => {
  const iris = /*IRIS*/[]
  const source = /*EXAMPLES*/{}
  const values = (n, fn) => Array.from({length:n}, (_,i)=>fn(i))
  const grid = (n, step) => values(n, i=>values(n, j=>[
    (i-(n-1)/2)*step, (j-(n-1)/2)*step
  ])).flat()
  const wave = values(101, i=>{
    const x=i/10
    const y=+(Math.sin(2*x)*.86+.14*Math.sin(4*x)).toFixed(4)
    return [x,i>=52&&i<=55 ? null : y]
  })
  const distribution = values(4,i=>[
    i,iris.filter(row=>Math.floor(row.sepal-4)===i).length
  ])
  return [
    {name:"summary",kind:"interval",label:"Mean ± SD",rows:iris,
      source:source.summary,
      info:"Each dot marks the average petal length of 50 flowers. Whiskers extend one sample standard deviation in each direction."},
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
    example("surface","Ridge study","An artificial mountain ridge cut by a winding channel. WebGPU constructs and shades the mesh from a regular elevation grid.",262144),
    example("scatter","Attractor","A million iterations of a nonlinear map. Dense patterns appear where the orbit repeatedly visits the same region.",1048576)
  ]
}
