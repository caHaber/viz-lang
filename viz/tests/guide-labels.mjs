import assert from "node:assert/strict"
import {drawGuideLabels,guideTooltipPlacement} from "../web/interaction.js"

const emptyPen=()=>{
  const boxes=[],labels=[]
  const pen={boxes,labels,save(){},restore(){},strokeRect(){},
    measureText:text=>({width:Array.from(text).length*6}),
    fillRect(x,y,width,height){boxes.push([x,y,x+width,y+height])},
    fillText(text,x,y){labels.push([text,x,y])},
  }
  return pen
}
const guide=(label,axis,bounds,end=null)=>({label,axis,bounds,end})
const guides=[
  guide("Target","y",[43,85,305,85]),
  guide("Survey period","x",[95,25,189,240],8),
  guide("Outside","y",null),
  guide("An extremely long guide title with 🪸 emoji","x",[230,25,230,240]),
]
const pin=[32,60,113,81],note=[136,24,207,48]
const obstacles=[pin,note],width=320,height=265
const pen=emptyPen(),palette=["navy","light","tan","orange","ink","grid","paper","muted"]
const output=drawGuideLabels(pen,guides,palette,width,height,obstacles)
assert.deepEqual(output,pen.boxes)
assert.equal(output.length,3)
assert.deepEqual(pen.labels.map(([text])=>text),["Target","Survey period","An extremely long guide title w…"])
const overlaps=([l,t,r,b],[x,y,u,v])=>l<u&&x<r&&t<v&&y<b
for(const [i,box] of output.entries()){
  const [l,t,r,b]=box
  assert.ok(l>=4&&t>=4&&r<=width-4&&b<=height-4)
  for(const blocker of [pin,note,...output.slice(0,i)])assert.equal(overlaps(box,blocker),false)
}
const blocked=emptyPen()
assert.deepEqual(drawGuideLabels(blocked,guides,palette,width,height,[[0,0,width,height]]),[])
assert.deepEqual(blocked.labels,[])
assert.deepEqual(drawGuideLabels(emptyPen(),guides,palette,15,18,[]),[])
const candidates=[[5,8],[55,8],[5,48]]
assert.deepEqual(guideTooltipPlacement(candidates,45,20,[[0,0,53,35]]),[55,8])
assert.deepEqual(guideTooltipPlacement(candidates,45,20,[[0,0,90,70],[5,45,18,70]]),[55,8],
  "when every candidate overlaps, keep the least obstructing tooltip visible")
console.log("Guide labels fit narrow charts without collisions and skip invisible guides")
