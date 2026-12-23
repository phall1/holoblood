// Suspension bridge built from boxes and two cable paths.
const P=[];
const box=(a,b)=>{const q=[];for(const z of [a[2],b[2]])for(const y of [a[1],b[1]])for(const x of [a[0],b[0]])q.push([x,y,z]);
  for(const f of [[4,5,7],[4,7,6],[1,0,2],[1,2,3],[5,1,3],[5,3,7],[0,4,6],[0,6,2],[6,7,3],[6,3,2],[0,1,5],[0,5,4]])for(const k of f)P.push(q[k]);};
const flush=(id,color,label)=>world.put(id,{kind:"mesh",label,color,source:"procedural",status:"simulated",data:{points:P.splice(0)}});
box([-2.4,-0.03,-0.2],[2.4,0.03,0.2]);flush("deck","#5c6672","Deck");
for(const x of [-1.2,1.2]){for(const z of [-0.23,0.23])box([x-0.05,-0.6,z-0.04],[x+0.05,0.9,z+0.04]);for(const y of [0.35,0.8])box([x-0.04,y,-0.23],[x+0.04,y+0.07,0.23]);}
flush("towers","#d6452b","Towers");
const h=x=>Math.abs(x)<=1.2?0.12+0.76*(x/1.2)**2:Math.max(0.03,0.88*(2.4-Math.abs(x))/1.2);
for(const z of [-0.23,0.23]){
  const points=[];for(let i=0;i<=96;i++){const x=-2.4+i*0.05;points.push([x,h(x),z]);}
  world.put("cable"+z,{kind:"path",color:"#ff8756",source:"procedural",status:"simulated",data:{points}});
  for(let i=1;i<24;i++){const x=-2.4+i*0.2;box([x-0.006,0.03,z-0.006],[x+0.006,h(x),z+0.006]);}
}
flush("hangers","#e8a088","Hangers");
world.camera({yaw:0.6,pitch:0.25,distance:4.2,target:[0,0.1,0]});world.view("atlas");return "ok";
