// The same dimensionless clock addresses the two Atlas timelines and their
// checked charts. These values describe the fictional circular flight.
export const flightClock=Object.freeze({ascent:9,period:92.4,end:9+92.4})
export function linkedTime(){
  const values=new URLSearchParams(location.search).getAll("t")
  const fraction=/^(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$/
  const [value]=values
  if(values.length!==1||value.trim()!==value||!fraction.test(value))return undefined
  const time=Number(value)
  if(time>=0&&time<=1)return time
}
