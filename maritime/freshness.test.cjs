const test = require("node:test");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const fs = require("node:fs");
const source = ["paths", "spatial", "world", "host"]
  .map((name) => fs.readFileSync(require.resolve(`./${name}.js`), "utf8"))
  .join("\n");
const epoch = 1800000000;

function sample(t = epoch, imo = "1020643") {
  const metadata = {
    title: "Example",
    fetched: new Date(t * 1000).toISOString(),
    source: "https://example.org/",
  };
  return {
    ais: {
      ...metadata,
      source: "https://www.digitraffic.fi/en/marine-traffic/",
      vessels: [{
        name: "Cargo", imo, mmsi: "228492700", type: "Cargo",
        points: [[t - 60, 1, 2], [t, 1, 2]],
      }],
    },
    ports: { ...metadata, ports: [] },
    registry: { ...metadata, edges: [] },
    sanctions: { ...metadata, vessels: [] },
    freshness: { ais: { current: true, lastSuccess: t, interval: 60, failures: 0 } },
  };
}

// Exercise the exported host and evidence model with controllable time and I/O.
async function open(query = {}, initial = sample()) {
  const nodes = {};
  const element = () => ({
    value: "", dataset: {}, children: [],
    append(...items) { this.children.push(...items); },
    replaceChildren(...items) { this.children = items; },
    setAttribute() {},
  });
  const state = { nodes, now: epoch, calls: 0, response: sample() };
  const start = vm.runInNewContext(source + "\nstartObservatory", {
    document: {
      createElement: element,
      getElementById(id) { return nodes[id] ??= element(); },
    },
    createMaritimeMap: () => ({ draw() {} }),
    createEvidenceGraph: () => ({ draw() {} }),
    location: { hostname: "127.0.0.1", protocol: "http:" },
    URL, AbortSignal, performance,
    Date: class extends Date { static now() { return state.now * 1000; } },
    cancelAnimationFrame() {},
    requestAnimationFrame: () => 1,
    setTimeout(fn, delay) { state.delay = delay; state.poll = fn; },
    async fetch(path, options) {
      state.calls++;
      state.validator = options.headers["If-None-Match"];
      if (state.response === null) throw Error("offline");
      return {
        status: state.response === 304 ? 304 : 200,
        ok: true, json: async () => state.response,
        headers: { get: () => `tag${state.calls}` },
      };
    },
  });
  nodes.scope = { value: "tracks" };
  start({ data: initial, query: { excludeSources: [], ...query } });
  await new Promise(setImmediate);
  return state;
}

test("304 ages out, failures back off and only verified responses advance validators", async () => {
  const s = await open();
  const { sync, stamp, alert } = s.nodes;
  assert.match(sync.textContent, /LIVE AIS/);
  const previous = stamp.textContent;
  s.now += 121;
  s.response = 304;
  await s.poll();
  assert.match(sync.textContent, /STALE/);
  s.response = null;
  for (const delay of [30000, 60000, 120000, 120000]) {
    await s.poll();
    assert.equal(s.delay, delay);
    assert.match(sync.textContent, /DISCONNECTED/);
  }
  s.response = sample(s.now);
  s.response.ais.vessels[0].points[0][1] = 181;
  await s.poll();
  assert.match(alert.textContent, /Keeping last snapshot/);
  assert.equal(stamp.textContent, previous);
  s.response = sample(s.now);
  await s.poll();
  assert.equal(s.validator, "tag1");
  assert.match(sync.textContent, /LIVE AIS/);
  assert.equal(s.delay, 15000);
  assert.notEqual(stamp.textContent, previous);
});

test("provider failure and passive serving cannot imply live data", async () => {
  const s = await open();
  s.response.errors = { ais: "Refresh failed" };
  await s.poll();
  assert.match(s.nodes.sync.textContent, /DISCONNECTED/);
  delete s.response.errors;
  delete s.response.freshness;
  await s.poll();
  assert.match(s.nodes.sync.textContent, /LOCAL SNAPSHOT/);
});

test("manual cutoff, active replay and missing selection hold until Latest", async () => {
  const s = await open();
  const { play, clock, identity, latest, sync } = s.nodes;
  play.onclick();
  s.response = sample(++s.now);
  await s.poll();
  assert.equal(play.textContent, "Pause");
  clock.value = epoch - 30;
  clock.oninput();
  s.response = sample(++s.now);
  await s.poll();
  assert.equal(clock.value, epoch - 30);
  latest.onclick();
  assert.equal(clock.value, s.now);
  s.response = sample(++s.now, "9252967");
  await s.poll();
  assert.match(sync.textContent, /HELD/);
  assert.equal(identity.textContent, "imo:1020643");
  latest.onclick();
  assert.equal(identity.textContent, "imo:9252967");
});

test("scoped and frozen pages never request unfiltered data", async () => {
  for (const query of [{ scoped: true }, { knownAt: epoch }]) {
    const data = sample();
    data.registry.withheld = true;
    const s = await open(query, data);
    assert.equal(s.calls, 0);
    const hidden = s.nodes.sources.children[2];
    assert.match(hidden.textContent, /withheld/);
    assert.equal(hidden.children.length, 0);
  }
});

test("every nonempty source subset opens offline with a populated scope", async () => {
  const fields = { ais: "vessels", registry: "edges", sanctions: "vessels", ports: "ports" };
  for (let mask = 1; mask < 16; mask++) {
    const data = sample();
    delete data.freshness;
    const ship = { name: "Other", imo: "9252967", reference: "R1" };
    data.registry.edges.push({ ...ship, company: "Owner", company_id: "1", relation: "owner" });
    data.sanctions.vessels.push({ ...ship, regime: "Example" });
    data.ports.ports.push({ name: "Pier", id: "1", lon: 10, lat: 40 });
    Object.entries(fields).forEach(([key, rows], i) => {
      if (!(mask & (1 << i)))
        data[key] = mask % 2 ? { withheld: true, [rows]: [] } : { withheld: true };
    });
    const { calls, nodes } = await open({ scoped: true }, data);
    assert.equal(calls, 0);
    assert.match(nodes.count.textContent, /^[1-9]/);
    const single = { 1: "tracks", 2: "linked", 4: "listed", 8: "ports" };
    if (single[mask]) assert.equal(nodes.scope.value, single[mask]);
    if (mask === 8) assert.equal(nodes.identity.textContent, "port:1");
  }
});
