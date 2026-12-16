export const flowDomain=[[0,2],[0,1]]
export const flowDt=.025
export const flowLimit=1200
export const flowTrailSlots=72
export const flowFields={
  gyre:{title:"Oscillating double gyre",u:"gyre_u",v:"gyre_v",
    provenance:"Synthetic double gyre. Two counter-rotating cells shift over a 10 s period. Checked viz-lang velocity components use a polynomial wave approximation."},
  cell:{title:"Steady circulation cell",u:"cell_u",v:"cell_v",
    provenance:"Independent synthetic field from the polynomial streamfunction 0.45 x(2−x)y(1−y). The cell rotates steadily with zero normal velocity on its boundary."},
}

export function flowBox(width,height){
  const scale=Math.max(1,Math.min((width-52)/2,height-52))
  return {x:(width-2*scale)/2,y:(height-scale)/2,width:2*scale,height:scale}
}
