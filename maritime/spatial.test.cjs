const assert = require("node:assert/strict");
const {readFileSync} = require("node:fs");
const {join} = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const context = vm.createContext({});
vm.runInContext(readFileSync(join(__dirname, "spatial.js"), "utf8"), context);
const {createPortIndex} = context;

function bruteForce(ports, lon, lat, limitKm) {
  const rad = Math.PI / 180;
  let best = null;
  for (const port of ports) {
    const h = Math.sin((port.lat - lat) * rad / 2) ** 2 +
      Math.cos(lat * rad) * Math.cos(port.lat * rad) *
      Math.sin((port.lon - lon) * rad / 2) ** 2;
    const distanceKm = 2 * 6371.0088 * Math.asin(Math.sqrt(Math.min(1, h)));
    if (distanceKm <= limitKm && (!best || distanceKm < best.distanceKm)) {
      best = {port, distanceKm};
    }
  }
  return best;
}

test("empty index, coincident ports, inclusive cutoff and input-order ties", () => {
  assert.equal(createPortIndex([]).nearest(0, 0, 10), null);
  const first = {lon: -180, lat: 10};
  const {nearest} = createPortIndex([first, {...first}]);
  assert.equal(nearest(180, 10, 0).port, first);
  const {distanceKm} = nearest(179.9, 10, 12);
  assert.equal(nearest(179.9, 10, distanceKm).port, first);
  assert.equal(nearest(179.9, 10, distanceKm - 1e-8), null);
});

test("polar longitude convergence and near-antipodal accuracy", () => {
  for (const sign of [-1, 1]) {
    const pole = {lon: 120, lat: sign * 90};
    assert.equal(createPortIndex([pole]).nearest(-40, pole.lat, 0).port, pole);
    const across = {lon: 180, lat: sign * 89.99};
    const {nearest} = createPortIndex([across, {lon: 0, lat: sign * 89.95}]);
    assert.equal(nearest(0, sign * 89.99, 3).port, across);
  }
  const near = {lon: 179.9999999, lat: 0};
  const hit = createPortIndex([{lon: 180, lat: 0}, near]).nearest(0, 0, 21000);
  assert.equal(hit.port, near);
  assert.ok(Math.abs(hit.distanceKm - near.lon * Math.PI / 180 * 6371.0088) < 1e-9);
});

test("repeated global and bounded queries match a haversine scan", () => {
  let seed = 12345;
  function random() {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 2 ** 32;
  }
  const ports = Array.from({length: 1000}, (_, id) => ({
    id, lon: random() * 360 - 180, lat: random() * 180 - 90
  }));
  const {nearest} = createPortIndex(ports);
  for (let i = 0; i < 500; i++) {
    const lon = random() * 360 - 180;
    const lat = random() * 180 - 90;
    const limit = i % 2 ? Infinity : random() * 500;
    const expected = bruteForce(ports, lon, lat, limit);
    const actual = nearest(lon, lat, limit);
    assert.equal(actual?.port, expected?.port);
    if (expected) assert.ok(Math.abs(actual.distanceKm - expected.distanceKm) < 1e-8);
  }
});
