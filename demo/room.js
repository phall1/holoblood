// Meridian • global relay exercise. Run in a dedicated demo session.
// Vendored Natural Earth 1:110m Populated Places, v5.1.2 (public domain).
// Selected features: local key, properties.name, geometry.coordinates [lon, lat].
// Coordinates are the only observations. No live traffic or operational claims.
const catalog = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/v5.1.2/geojson/ne_110m_populated_places_simple.geojson";
const places = [
  ["sfo", "San Francisco", -122.3996, 37.784263],
  ["nyc", "New York", -73.995718, 40.721562],
  ["scl", "Santiago", -70.650504, -33.440205],
  ["sao", "São Paulo", -46.626966, -23.556734],
  ["lon", "London", -0.118668, 51.501941],
  ["sto", "Stockholm", 18.0663, 59.324127],
  ["dkr", "Dakar", -17.475076, 14.717778],
  ["los", "Lagos", 3.389585, 6.445208],
  ["cpt", "Cape Town", 18.433042, -33.918065],
  ["nbo", "Nairobi", 36.814711, -1.281401],
  ["cai", "Cairo", 31.248022, 30.051906],
  ["ist", "Istanbul", 28.974277, 41.017602],
  ["dxb", "Dubai", 55.286946, 25.214912],
  ["bom", "Mumbai", 72.875839, 19.068408],
  ["sin", "Singapore", 103.853875, 1.294979],
  ["sha", "Shanghai", 121.434559, 31.218398],
  ["tyo", "Tokyo", 139.749462, 35.686963],
  ["syd", "Sydney", 151.212548, -33.871373]
];

const exercise = "Meridian / synthetic relay exercise";
const cyan = "#67efff";
const amber = "#ffb34f";
const rad = Math.PI / 180;
world.view("atlas");
for (const id of Object.keys(world.entities())) {
  if (id.startsWith("meridian.field.")) world.remove(id);
}
world.camera({yaw: 38 * rad, pitch: 13 * rad, distance: 3.35, target: [0, 0, 0]});
world.timeline({time: 6, speed: 1});
world.put("earth", {kind: "globe", size: 1, color: "#239abc"});
world.put("orbit", {kind: "ring", size: 1.29, color: "#439ab7", data: {tilt: 0.32, speed: 0.18}});
world.put("dust", {kind: "particles", size: 1.55, color: "#419cbf", data: {count: 320, speed: 0.03}});

const positions = {};
const callouts = ["lon", "dkr", "cpt", "cai", "nbo", "dxb", "sin"];
for (const [key, name, lon, lat] of places) {
  const radius = 1.012 * Math.cos(lat * rad);
  const position = [radius * Math.sin(lon * rad), 1.012 * Math.sin(lat * rad), radius * Math.cos(lon * rad)];
  positions[key] = position;
  world.put("city." + key, {
    kind: "node", label: callouts.includes(key) ? name : "", position, color: cyan,
    size: callouts.includes(key) ? 3.5 : 2, status: "observed", source: catalog,
    data: {name, longitude: lon, latitude: lat}
  });
}

// Fictional one-way circuits. The Nairobi–Dubai circuit exceeds the 100 ms budget.
const circuits = [
  ["sfo", "nyc", 66], ["nyc", "lon", 73], ["sfo", "scl", 94],
  ["scl", "sao", 36], ["sao", "dkr", 77], ["dkr", "lon", 63],
  ["lon", "sto", 26], ["sto", "ist", 41], ["lon", "cai", 58],
  ["dkr", "los", 42], ["los", "cpt", 68], ["los", "nbo", 51],
  ["cpt", "nbo", 55], ["nbo", "cai", 49], ["cai", "dxb", 35],
  ["ist", "dxb", 46], ["nbo", "dxb", 184], ["dxb", "bom", 28],
  ["bom", "sin", 52], ["nbo", "sin", 92], ["sin", "sha", 61],
  ["sha", "tyo", 32], ["sin", "syd", 87], ["tyo", "sfo", 98]
];

// Normalize interpolated directions onto the sphere, then lift the midpoint.
function arc(a, b) {
  const points = [];
  const span = Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
  for (let i = 0; i <= 24; i++) {
    const t = i / 24;
    const v = a.map((x, k) => x + (b[k] - x) * t);
    const scale = (1.012 + 0.23 * span * Math.sin(Math.PI * t)) / Math.hypot(...v);
    points.push(v.map(x => x * scale));
  }
  return points;
}

for (const [from, to, latency_ms] of circuits) {
  const points = arc(positions[from], positions[to]);
  const delayed = latency_ms > 100;
  world.put("route." + from + "." + to, {
    kind: "path", color: delayed ? amber : "#29a9c9",
    source: exercise, status: "simulated",
    data: {from: "city." + from, to: "city." + to, latency_ms, points}
  });
  if (delayed) {
    world.put("alert", {
      kind: "track", label: "SIM / 184 ms", color: amber, size: 5,
      source: exercise, status: "simulated",
      data: {trail: 2, samples: points.map((p, i) => [i / 2, ...p])}
    });
  }
}
world.select("alert");
return {observed_places: places.length, simulated_routes: circuits.length, exercise};
