// Run in a fresh session. Scrub 0–8 seconds or reverse from time 8.
const cold = "#34deff";
const hot = "#ff9550";
const flat = [[-1,0,-1],[1,0,-1],[1,0,1],[-1,0,1]];
const folded = [[-1,0.6,-1],[1,-0.6,-1],[1,0.6,1],[-1,-0.6,1]];
const low = [0,-0.25,0];
const high = [0,1.1,0];

function facets(rim, tip) {
  const points = [];
  for (let i = 0; i < 4; i++) {
    points.push(rim[i], rim[(i+1)%4], tip);
  }
  return points;
}

function shape(id, kind, start, end) {
  world.put(id, {kind, status:"simulated", color:cold, data:{
    points:start, keyframes:[
      {time:0, points:start, color:cold, ease:"smooth"},
      {time:4, points:end, color:hot, ease:"smooth"},
      {time:8, points:start, color:cold}
    ]
  }});
}

shape("fold", "mesh", facets(flat, low), facets(folded, high));
shape("rim", "path", [...flat, flat[0]], [...folded, folded[0]]);
world.put("tip", {kind:"node", status:"simulated", label:"APEX", data:{keyframes:[
  {time:0, position:low, size:4, color:cold, ease:"smooth"},
  {time:4, position:high, size:10, color:hot, ease:"smooth"},
  {time:8, position:low, size:4, color:cold}
]}});
world.put("orbit.camera", {kind:"panel", hidden:true, data:{camera_keyframes:[
  {time:0, yaw:-0.7, pitch:0.7, distance:4.8, target:[0,0,0], ease:"smooth"},
  {time:4, yaw:0.6, pitch:0.28, distance:4, target:[0,0.2,0], ease:"smooth"},
  {time:8, yaw:2.3, pitch:0.7, distance:4.8, target:[0,0,0]}
]}});
world.view("atlas");
world.timeline({time:0, speed:1});
return {duration:8, peak:4};
