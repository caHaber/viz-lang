// Sanzo Wada color combinations and archival paper neutrals.
// Ordered for the shader as four pigments, ink, grid, paper, muted text.
export const palettes = {
  coast: ["#202D85","#A6E6DB","#D99E73","#DE4500","#161E4A","#D5DBD8","#F7F6F1","#4D5870"],
  kiln: ["#1B3644","#B5FFC2","#F2AD78","#A93400","#1B3644","#CED8DC","#F4F6F5","#4E636F"],
  dusk: ["#340059","#BFABCC","#1B3644","#FFB852","#1B142B","#D9D2E3","#F6F4F9","#574F6B"],
  grove: ["#172713","#BCD382","#340059","#328E13","#172713","#D5DFCF","#F5F7EC","#495944"]
}

export function applyPalette(key, root=document.documentElement) {
  const colors=palettes[key]
  const tokens=["primary","light","middle","accent","ink","grid","paper","muted"]
  colors.forEach((v,i)=>root.style.setProperty("--"+tokens[i],v))
  root.style.setProperty("--action-ink",key==="dusk"?colors[4]:"#FFFFFF")
  return colors
}
