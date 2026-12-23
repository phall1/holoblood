// Bubble sort: each bar is a mesh whose position keyframes replay the swaps.
const v=[7,2,9,4,1,8,3,6,5,10], n=v.length, slot=i=>[(i-(n-1)/2)*0.3,0,0];
const keys=v.map((_,i)=>[{time:0,position:slot(i),ease:"smooth"}]), order=v.map((_,i)=>i);
let t=0;
for(let a=0;a<n;a++)for(let b=0;b<n-1-a;b++){
  if(v[order[b]]<=v[order[b+1]])continue;
  const pair=[order[b],order[b+1]];
  for(const k of pair)keys[k].push({time:t+0.01,position:slot(order.indexOf(k)),ease:"smooth"});
  order[b]=pair[1];order[b+1]=pair[0];t+=0.5;
  for(const k of pair)keys[k].push({time:t,position:slot(order.indexOf(k)),ease:"smooth"});
}
const faces=[[4,5,6],[4,6,7],[1,0,3],[1,3,2],[5,1,2],[5,2,6],[0,4,7],[0,7,3],[7,6,2],[7,2,3],[0,1,5],[0,5,4]];
for(let i=0;i<n;i++){
  const w=0.11,y=-0.7,h=y+v[i]*0.15;
  const q=[[-w,y,-w],[w,y,-w],[w,h,-w],[-w,h,-w],[-w,y,w],[w,y,w],[w,h,w],[-w,h,w]];
  const c=Math.round(60+v[i]*18).toString(16).padStart(2,"0");
  world.put("bar"+v[i],{kind:"mesh",label:String(v[i]),color:"#20"+c+"ff",position:slot(i),source:"bubble sort demo",status:"simulated",data:{points:faces.flat().map(k=>q[k]),keyframes:keys[i]}});
}
world.camera({yaw:0.25,pitch:0.2,distance:4,target:[0,0,0]});world.timeline({time:0,speed:1});world.view("atlas");
return {duration:t,final:order.map(i=>v[i])};
