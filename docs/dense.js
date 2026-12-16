// Each scene uses a single contiguous input. These parameters describe the
// sampling lattice. The viz-lang kernels define the braided geometry itself.
export function denseInput(name,rows){
  if(![65536,262144,1048576].includes(rows))throw new RangeError("Choose 64 K, 256 K or 1 M rows")
  if(name==="braid"){
    const values=new Float32Array(rows*3)
    const steps=rows===65536?1024:rows===262144?2048:4096
    const strands=rows/steps
    for(let i=0;i<strands;i++){
      const phase=(i%8+(i/strands-.5)*.55)/8
      const radius=.13+.21*(i/strands)**1.5
      for(let j=0;j<steps;j++){
        const k=(i*steps+j)*3
        values[k]=(j+(i*.61803398875)%1)/steps
        values[k+1]=phase
        values[k+2]=radius
      }
    }
    return {values,columns:["t","strand","offset"],recipe:{steps,strands,shape:"A (2,3) torus knot. Phase and strand are measured in turns."}}
  }
  if(name==="spiral"){
    // A fixed seed makes sample prefixes identical at every density.
    const values=new Float32Array(rows*4),seed=2447
    let state=seed
    const u=()=>((state=(Math.imul(state,1664525)+1013904223)>>>0)/4294967296)
    for(let i=0;i<rows;i++){
      const k=i*4
      values[k]=u()**.8
      values[k+1]=(i%4)/4
      values[k+2]=u()+u()+u()-1.5
      values[k+3]=u()+u()-1
    }
    return {values,columns:["radius","arm","jitter","depth"],recipe:{seed,arms:4,shape:"Synthetic disk parameters. Distances are relative and angles are in turns."}}
  }
  if(name==="interference"){
    const side=Math.sqrt(rows),values=new Float32Array(rows*2)
    for(let i=0;i<rows;i++){
      values[2*i]=3*(i%side)/(side-1)-1.5
      values[2*i+1]=3*Math.floor(i/side)/(side-1)-1.5
    }
    return {values,columns:["x","y"],recipe:{side,extent:[-1.5,1.5],shape:"Dimensionless sampling grid. Both waves are evaluated in the chart."}}
  }
  if(name==="surface"){
    const side=Math.sqrt(rows),values=new Float32Array(rows*3)
    for(let j=0;j<side;j++)for(let i=0;i<side;i++){
      const x=2*i/(side-1)-1,y=2*j/(side-1)-1,k=3*(j*side+i)
      const a=x+.26*Math.sin(3*y)+.08*Math.cos(7*y),r=Math.hypot(a,y)
      const rim=.73*Math.exp(-((r-.52)**2)*55)
      const slope=.21*Math.exp(-1.8*r*r)*Math.cos(12*x-5*y)
      const river=.15*Math.exp(-((x-.23*Math.cos(5*y))**2)*200)
      const detail=.055*Math.sin(24*y+15*x)*Math.cos(12*x-9*y)+.019*Math.cos(51*x+37*y)
      values[k]=x*4;values[k+1]=y*4;values[k+2]=(rim+slope-river+detail)*850
    }
    const units={x:"km",y:"km",z:"m"}
    return {values,columns:["x","y","z"],recipe:{side,units,shape:"Analytic ring ridge with a winding channel. Synthetic elevation model."}}
  }
  if(name==="scatter"){
    const values=new Float32Array(rows*2)
    let x=.01,y=.01
    for(let i=0;i<rows;i++){
      const a=Math.sin(1.641*y)-Math.cos(1.902*x)
      y=Math.sin(.316*x)-Math.cos(1.525*y)
      x=a;values[2*i]=x;values[2*i+1]=y
    }
    return {values,columns:["x","y"],recipe:{shape:"Deterministic two-dimensional attractor",initial:[.01,.01],coefficients:[1.641,1.902,.316,1.525]}}
  }
  throw Error("Unknown dense scene")
}

// A generated input can outlive a source edit. Only attach a definition
// identity when exporting the exact checked example it was sampled for.
export function generatedArrowOptions(name,id,recipe,fields){
  const metadata={source:"viz-lang synthetic "+name}
  if(id)metadata["viz.definition"]=id
  if(typeof recipe==="string")metadata["viz.recipe"]=recipe
  else{
    metadata["viz.generator"]=name
    metadata["viz.recipe"]=JSON.stringify(recipe)
    fields??=Object.fromEntries(Object.entries(recipe.units??{}).map(([col,unit])=>[col,{unit}]))
  }
  return {metadata,fields:fields??{}}
}
