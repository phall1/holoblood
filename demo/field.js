// After `holo demo`: synthetic latency under increasing load during a burst.
// X: seconds relative to burst center [-20,20]. Z: offered load [0,100]%.
// Y: latency in ms / 200. The given circuit latency anchors the peak.
const entities = world.entities();
const route = entities["route.nbo.dxb"];
if (!route) throw new Error("Load the Meridian demo first");
const peak = route.data.latency_ms;
const scenario = {status: "simulated", source: "Meridian / synthetic load test"};
for (const id of Object.keys(entities)) {
  if (id.startsWith("city.") || id.startsWith("route.") || ["alert", "earth", "dust", "orbit"].includes(id)) {
    world.patch(id, {hidden: true});
  }
}

const values = [];
for (let row = 0; row <= 40; row++) {
  const load = row / 40;
  const line = [];
  for (let second = -20; second <= 20; second++) {
    const burst = Math.exp(-((second / 6) ** 2) - ((load - 0.75) / 0.17) ** 2);
    line.push(24 + (peak - 24) * burst);
  }
  values.push(line);
}
world.put("meridian.field.latency", {
  ...scenario, kind: "surface", color: "#39ddeb", size: 1.25,
  data: {values, amplitude: 0.005, units: "ms", x: "seconds from burst", z: "load percent"}
});
world.put("meridian.field.base", {
  ...scenario, kind: "grid", size: 1.25, color: "#327398"
});
world.put("meridian.field.peak", {
  ...scenario, kind: "node", label: "SIM / " + peak + " ms", color: "#ffb34f", size: 5,
  position: [0, peak / 200, 0.625], data: {latency_ms: peak, load_percent: 75, second: 0}
});
world.view("field");
world.timeline({time: 6, speed: 1});
world.camera({yaw: -0.57, pitch: 0.5, distance: 3.95, target: [0, 0.28, 0]});
world.select("meridian.field.peak");
return {simulated_peak_ms: peak, load_percent: 75, samples: values.length * values[0].length};
