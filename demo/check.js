// Run immediately after room.js. No mutation: verify the atlas data in PsychoScript.
const state = world.inspect();
const cities = Object.keys(state.entities).filter(id => id.startsWith("city."));
const routes = Object.keys(state.entities).filter(id => id.startsWith("route."));
if (state.view !== "atlas" || state.selected !== "alert") throw new Error("Expected the initial atlas");
if (cities.length !== 18 || routes.length !== 24) throw new Error("Unexpected Meridian catalog size");
for (const id of cities) {
  const city = state.entities[id];
  if (city.status !== "observed" || !city.source.includes("ne_110m_populated_places_simple")) {
    throw new Error("Missing Natural Earth provenance: " + id);
  }
}
for (const id of routes) {
  const route = state.entities[id];
  const {from, to, points} = route.data;
  if (route.status !== "simulated") throw new Error("Unmarked simulation: " + id);
  for (const [key, point] of [[from, points[0]], [to, points[points.length - 1]]]) {
    const city = state.entities[key];
    if (point.some((x, i) => Math.abs(city.position[i] - x) > 0.000001)) {
      throw new Error("Detached endpoint: " + id);
    }
  }
}
return {cities: cities.length, routes: routes.length, endpoints: routes.length * 2};
