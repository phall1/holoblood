// Run in a fresh session. Both clouds share a center but rotate independently.
world.view("atlas");
world.camera({target: [0, 0, 0], yaw: 0.32, pitch: 0.66, distance: 4.6});
world.timeline({time: 0, speed: 1});
world.put("vortex.disk", {
  kind: "particles", status: "simulated", size: 1.56, color: "#38caff",
  data: {compute: true, mode: "vortex", count: 65536, pixels: 1.55, speed: 0.38, seed: 17}
});
world.put("vortex.heart", {
  kind: "particles", status: "simulated", size: 0.68, color: "#ffad45",
  data: {compute: true, mode: "attractor", count: 16384, pixels: 1.9, speed: -0.85, seed: 91}
});
