// holo --session charts open
// holo --session charts script demo/charts.js
world.view("atlas");
world.camera({target: [0, 0, 0], yaw: 0.18, pitch: 0.24, distance: 4.9});
world.timeline({time: 0, speed: 0});
const source = "Synthetic wind tunnel / demo/charts.js";
const trace = world.chart("tunnel.speed", {
  kind: "sparkline", label: "Speed / m/s", source: source, status: "simulated",
  position: [-1.8, 0.18, 0], width: 1.65, height: 0.68, color: "#5ceaff",
  values: [4, 6, 5, 7, 8, 6, 6, 9, 11, 7, 8, 6, 4, 5, 8, 9]
});
const bins = world.chart("tunnel.bins", {
  kind: "histogram", label: "Speed / counts", source: source, status: "simulated",
  position: [-1.8, -1.02, 0], width: 1.65, height: 0.7, depth: 0.17,
  color: "#ffb04d", values: [2, 2, 4, 2, 3, 2, 0, 1]
});
const vectors = [];
for (let i = -3; i <= 3; i++) {
  for (let j = -3; j <= 3; j++) {
    vectors.push([i * 0.25, j * 0.25, 0, -j, i, 1]);
  }
}
const wind = world.chart("tunnel.flow", {
  kind: "vector_field", label: "Flow / XYZ", source: source, status: "simulated",
  position: [1, 0, 0], scale: 0.055, color: "#81ffbc", vectors: vectors
});
return [trace, bins, wind];
