// After `holo demo`: turn the atlas into a schematic of simulated relays.
// The geographic position stays intact for comparison with graph_position.
const entities = world.entities();
if (!entities["route.nbo.dxb"]) throw new Error("Load the Meridian demo first");
const outgoing = {};
for (const [id, entity] of Object.entries(entities)) {
  if (!id.startsWith("route.")) continue;
  const {from, to} = entity.data;
  if (!outgoing[from]) outgoing[from] = [];
  outgoing[from].push(to);
}

// West to east, with two lanes for the northern and southern routes.
const stations = {
  sfo: [-1.75, 0.12], nyc: [-1.29, 0.48], scl: [-1.42, -0.49], sao: [-1, -0.69],
  lon: [-0.78, 0.61], sto: [-0.36, 0.88], dkr: [-0.79, -0.07], los: [-0.44, -0.36],
  cpt: [-0.15, -0.86], nbo: [0, -0.19], cai: [-0.16, 0.33], ist: [0.23, 0.75],
  dxb: [0.49, 0.26], bom: [0.91, 0.08], sin: [0.86, -0.52], sha: [1.33, 0.28],
  tyo: [1.67, 0.68], syd: [1.48, -0.82]
};
for (const [key, xy] of Object.entries(stations)) {
  const id = "city." + key;
  const city = entities[id];
  const affected = key === "nbo" || key === "dxb";
  world.patch(id, {
    label: key === "nbo" ? "Nairobi / SIM" : city.data.name.replace("São", "Sao"),
    links: outgoing[id] || [], hidden: false, status: "simulated",
    source: "Meridian / synthetic relay exercise", size: affected ? 6 : 4,
    color: affected ? "#ffb34f" : "#67efff",
    data: {...city.data, location_source: city.data.location_source || city.source, graph_position: [...xy, 0]}
  });
}
for (const id of Object.keys(entities)) {
  if (id.startsWith("route.") || id.startsWith("meridian.field.") || ["earth", "orbit", "dust", "alert"].includes(id)) {
    world.patch(id, {hidden: true});
  }
}
world.view("graph");
world.timeline({time: 6, speed: 1});
world.camera({yaw: 0, pitch: 0, distance: 3.5, target: [0, 0, 0]});
world.select("city.nbo");
return {simulated_relays: Object.keys(stations).length, affected: ["city.nbo", "city.dxb"]};
