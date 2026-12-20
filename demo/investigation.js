// After `holo demo`: freeze the alert and compare two-hop alternatives.
const entities = world.entities();
const alert = entities["route.nbo.dxb"];
if (!alert) throw new Error("Load the Meridian demo first");
const routes = Object.keys(entities).filter(id => id.startsWith("route."));
const {from, to, latency_ms} = alert.data;
let best = latency_ms;
let bypass = [];
for (const first of routes) {
  const a = entities[first].data;
  if (a.from !== from) continue;
  for (const second of routes) {
    const b = entities[second].data;
    if (b.from !== a.to || b.to !== to) continue;
    const cost = a.latency_ms + b.latency_ms;
    if (cost < best) {
      best = cost;
      bypass = [first, second];
    }
  }
}
if (!bypass.length) throw new Error("No shorter two-hop path in this scenario");
const via = entities[bypass[0]].data.to;
for (const id of Object.keys(entities)) {
  if (id.startsWith("meridian.field.")) world.patch(id, {hidden: true});
  if (id.startsWith("city.")) {
    const city = entities[id];
    world.patch(id, {
      hidden: ![from, to, via].includes(id), links: [], label: city.data.name,
      color: "#67efff", size: 3.5, status: "observed",
      source: city.data.location_source || city.source
    });
  }
  if (id.startsWith("route.")) {
    world.patch(id, {hidden: id !== "route.nbo.dxb" && !bypass.includes(id)});
  }
}
for (const id of bypass) world.patch(id, {color: "#67efff"});
world.patch("earth", {hidden: false});
world.patch("alert", {hidden: false, label: "SIM / " + latency_ms + " ms"});
world.patch("dust", {hidden: true});
world.patch("orbit", {hidden: true});
world.view("atlas");
world.timeline({time: 6, speed: 0});
world.camera({yaw: 0.76, pitch: 0.27, distance: 2.07, target: [0, 0, 0]});
world.select("alert");
return {scenario: "simulated", from, via, to, direct_ms: latency_ms, bypass_ms: best, saved_ms: latency_ms - best};
