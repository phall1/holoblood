// A procedural sculpture. Every point follows its own path through the cycle.
const simulated = {source:"HoloBlood / assembly study", status:"simulated"};
world.view("atlas");
world.timeline({time:0, speed:1});
world.camera({distance:4.15, pitch:0.22, yaw:-0.52, target:[0,0,0]});
world.put("assembly", {
  ...simulated, kind:"particles", size:1.04, color:"#37cdfc",
  data:{compute:true, mode:"shell", morph_to:"helix", count:100000, seed:5,
        pixels:0.64, speed:0.55, start:1, duration:5, pingpong:true}
});
for (let i=0; i<3; i++) {
  world.put("assembly.ring."+i, {...simulated, kind:"ring",
    color:i===2?"#ffb352":"#278dad", size:1.31+i*0.085,
    data:{speed:0.39+i*0.22, tilt:(i-1)*0.65}});
}
world.put("assembly.core",{...simulated,kind:"globe",size:0.19,
  color:"#ffbb56",data:{land:false}});
return {particles:100000, cycle_seconds:10};
