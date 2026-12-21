// Preserve conflicting source names. Only checksum-valid IMO numbers join vessels.
function requireField(ok, message) {
  if (!ok) throw Error(message);
}
function textField(value, field) {
  requireField(typeof value === "string" && value.trim(), `Missing ${field}`);
  return value;
}
function vesselId(imo) {
  textField(imo, "IMO");
  const sum = Array.from(imo.slice(0, 6)).reduce(
    (n, d, i) => n + Number(d) * (7 - i),
    0,
  );
  requireField(
    /^[1-9]\d{6}$/.test(imo) && sum % 10 === Number(imo[6]),
    `Invalid IMO ${imo}`,
  );
  return "imo:" + imo;
}
function coordinates(lon, lat) {
  requireField(
    Number.isFinite(lon) &&
      Math.abs(lon) <= 180 &&
      Number.isFinite(lat) &&
      Math.abs(lat) <= 90,
    "Invalid coordinates",
  );
}
function readDate(value) {
  if (!value) return undefined;
  const ms = Date.parse(value + "T00:00:00Z");
  requireField(
    Number.isFinite(ms) && new Date(ms).toISOString().slice(0, 10) === value,
    `Invalid date ${value}`,
  );
  return ms / 1000;
}
function sourceTime(doc, key) {
  if (doc.withheld === true && doc.fetched === undefined) {
    const field = {ais:"vessels",sanctions:"vessels",ports:"ports",registry:"edges"}[key];
    requireField(Array.isArray(doc[field]) && !doc[field].length, "Withheld source contains records");
    return null;
  }
  textField(doc.title, key + " title");
  requireField(/^https?:\/\//i.test(doc.source), `Invalid ${key} URL`);
  new URL(doc.source);
  const stamp = Date.parse(doc.fetched);
  requireField(
    Number.isFinite(stamp) && /(?:Z|[+-]\d\d:\d\d)$/.test(doc.fetched),
    `Invalid ${key} retrieval time`,
  );
  return stamp / 1000;
}
function trackAt(points, time) {
  let lo = 0,
    hi = points.length;
  while (lo < hi) {
    const mid = Math.floor((lo + hi) / 2);
    if (points[mid][0] <= time) lo = mid + 1;
    else hi = mid;
  }
  return points[lo - 1];
}
// Display safeguard for cargo/tanker reports, not a claim about the cause.
function discontinuities(points) {
  const breaks = new Map();
  const rad = Math.PI / 180;
  for (let i = 1; i < points.length; i++) {
    const [a, x, y] = points[i - 1],
      [b, u, v] = points[i];
    const h =
      Math.sin(((y - v) * rad) / 2) ** 2 +
      Math.cos(y * rad) *
        Math.cos(v * rad) *
        Math.sin(((x - u) * rad) / 2) ** 2;
    const km = 12742.0176 * Math.asin(Math.min(1, Math.sqrt(h)));
    const seconds = b - a;
    const knots = (km * 3600) / (seconds * 1.852);
    if (seconds > 1800 || knots > 60)
      breaks.set(i, { from: a, to: b, km, seconds, knots });
  }
  return breaks;
}
function snapshotAt(data, knownAt) {
  if (knownAt == null) return data;
  const result = { ...data };
  for (const [key, field] of Object.entries({
    ais: "vessels",
    ports: "ports",
    registry: "edges",
    sanctions: "vessels",
  })) {
    if (sourceTime(data[key], key) > knownAt)
      result[key] = { ...data[key], [field]: [], withheld: true };
  }
  return result;
}
function buildMaritimeWorld(data) {
  const byId = new Map(),
    edges = [],
    ports = [],
    vessels = [];
  const fetched = {};
  for (const key of ["ais", "ports", "sanctions", "registry"])
    fetched[key] = sourceTime(data[key], key);
  let first = Infinity,
    last = -Infinity,
    fixes = 0;
  function add(id, kind, name, extra = {}) {
    textField(name, kind + " name");
    if (!byId.has(id))
      byId.set(id, { id, kind, name, listed: false, ...extra });
    return byId.get(id);
  }
  function ship(row) {
    const id = vesselId(row.imo);
    if (!byId.has(id))
      vessels.push(
        add(id, "vessel", row.name, {
          imo: row.imo,
          points: [],
          listings: [],
          links: [],
          aliases: [],
        }),
      );
    const node = byId.get(id);
    textField(row.name, "vessel name");
    if (row.name !== node.name && !node.aliases.includes(row.name))
      node.aliases.push(row.name);
    return node;
  }
  function connect(a, b, relation, source, row) {
    const edge = {
      from: a.id,
      to: b.id,
      relation: textField(relation, "relation"),
      source,
      reference: textField(row.reference, "reference"),
      observed: fetched[source],
    };
    if (row.date) edge.since = readDate(row.date);
    edges.push(edge);
    return edge;
  }
  const mmsis = new Set();
  function track(row) {
    const v = ship(row);
    requireField(
      /^[2-7]\d{8}$/.test(textField(row.mmsi, "MMSI")) && !mmsis.has(row.mmsi),
      `Invalid or ambiguous MMSI ${row.mmsi}`,
    );
    mmsis.add(row.mmsi);
    requireField(
      !v.points.length && Array.isArray(row.points) && row.points.length,
      `Empty or duplicate track ${v.id}`,
    );
    let previous = 0;
    for (const [t, lon, lat] of row.points) {
      coordinates(lon, lat);
      requireField(
        Number.isSafeInteger(t) && t > previous && t <= fetched.ais,
        `Invalid timestamp order ${v.id}`,
      );
      previous = t;
    }
    first = Math.min(first, row.points[0][0]);
    last = Math.max(last, previous);
    fixes += row.points.length;
    Object.assign(v, { points: row.points, mmsi: row.mmsi, type: row.type });
    v.breaks = discontinuities(row.points);
  }
  for (const row of data.ais.vessels) track(row);
  for (const row of data.sanctions.vessels) {
    const v = ship(row);
    requireField(
      !byId.has("designation:" + row.reference),
      "Repeated UK reference " + row.reference,
    );
    v.listed = true;
    v.listings.push(row);
    const entry = add(
      "designation:" + row.reference,
      "designation",
      row.reference,
      { record: row },
    );
    const regime = add("regime:" + row.regime, "regime", row.regime);
    connect(v, entry, "listed under", "sanctions", row);
    connect(entry, regime, "regime", "sanctions", row);
  }
  for (const row of data.registry.edges) {
    const v = ship(row);
    const company = add(
      "company:" + textField(row.company_id, "company id"),
      "company",
      row.company,
    );
    v.links.push(connect(v, company, row.relation, "registry", row));
  }
  for (const row of data.ports.ports) {
    const id = "port:" + textField(row.id, "port id");
    coordinates(row.lon, row.lat);
    requireField(!byId.has(id), "Duplicate " + id);
    ports.push(
      add(id, "port", row.name, {
        lat: row.lat,
        lon: row.lon,
        country: row.country,
      }),
    );
  }
  const nodes = Array.from(byId.values());
  const tracks = vessels.filter((v) => v.points.length);
  const listed = vessels.filter((v) => v.listed);
  const matches = tracks.filter((v) => v.listed);
  const interrupted = tracks.filter((v) => v.breaks.size);
  const stats = {
    vessels: vessels.length,
    tracks: tracks.length,
    fixes,
    first: fixes ? first : null,
    last: fixes ? last : null,
    listed: listed.length,
    matched: matches.length,
    interrupted: interrupted.length,
    ports: ports.length,
    relationships: data.registry.edges.length,
    companies: nodes.filter((n) => n.kind === "company").length,
  };
  const spatial = createPortIndex(ports);
  function location(v, time = last) {
    const point = trackAt(v.points, time);
    if (!point) return null;
    const [epoch, lon, lat] = point;
    return { epoch, lon, lat, within25Km: spatial.nearest(lon, lat, 25) };
  }
  return {
    data,
    stats,
    byId,
    nodes,
    edges,
    ports,
    vessels,
    tracks,
    matches,
    interrupted,
    listed,
    location,
    fetched,
  };
}

function proximityEdges(world, time) {
  const result = [];
  for (const v of world.tracks) {
    const fix = world.location(v, time ?? undefined);
    if (!fix?.within25Km) continue;
    const { port, distanceKm } = fix.within25Km;
    result.push({
      from: v.id,
      to: port.id,
      source: "ais+ports",
      relation: `${distanceKm.toFixed(1)} km away`,
      reference: `Derived proximity only · ${v.mmsi} at ${new Date(fix.epoch * 1000).toISOString()} · ${port.id}`,
      since: fix.epoch,
      observed: Math.max(world.fetched.ais, world.fetched.ports),
    });
  }
  return result;
}
function evidenceView(world, query) {
  const { time, knownAt, includeRegimes, excludeSources = [] } = query;
  function allowed(e) {
    if (!includeRegimes && e.relation === "regime") return false;
    if (excludeSources.includes(e.source)) return false;
    if (knownAt != null && e.observed > knownAt) return false;
    if (time == null) return true;
    // Undated associations describe the published snapshot only.
    return e.since != null && e.since <= time;
  }
  const edges = world.edges.filter(allowed);
  if (query.proximity)
    edges.push(...proximityEdges(world, query.positionTime ?? time));
  const index = createPathIndex(world.nodes, edges);
  return { edges, index };
}
