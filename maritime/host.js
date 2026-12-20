function startObservatory({ data, query }, land) {
  const $ = (id) => document.getElementById(id);
  const write = (id, text) => ($(id).textContent = text);
  const utc = (t) =>
    new Date(t * 1000).toISOString().replace("T", " ").slice(0, 19) + " UTC";
  function tag(name, label) {
    const el = document.createElement(name);
    el.textContent = label;
    return el;
  }
  function link(key) {
    const doc = world.data[key];
    const a = tag("a", doc.title);
    a.href = doc.source;
    a.target = "_blank";
    a.rel = "noopener noreferrer";
    return a;
  }
  let world,
    view,
    route,
    selected = query.to ?? query.from,
    origin = query.to ? query.from : null;
  let time = query.time,
    following = query.time == null,
    graphMode = !!query.to,
    playing = 0;
  const map = createMaritimeMap($("map"), land, pick);
  const graph = createEvidenceGraph($("graph"), pick);
  const clock = $("clock");
  $("regimes").checked = query.includeRegimes;
  $("proximity").checked = query.proximity;
  $("ignore").checked = query.excludeSources.includes("registry");
  $("noList").checked = query.excludeSources.includes("sanctions");

  function inventory() {
    const s = world.stats;
    const stats = [
      ["AIS vessels", s.tracks],
      ["IMO matches", s.matched],
      ["UK oil listings", s.listed],
      ["OFAC links", s.relationships],
      ["Port records", s.ports],
    ];
    $("stats").replaceChildren(
      ...stats.map(([label, count]) => {
        const div = tag("div", "");
        div.className = "stat";
        div.append(tag("span", label), tag("b", count.toLocaleString()));
        return div;
      }),
    );
    write(
      "stamp",
      s.fixes ? `Latest AIS fix · ${utc(s.last)}` : "No AIS fixes",
    );
    $("sources").replaceChildren(
      ...["ais", "sanctions", "registry", "ports"].map((key) => {
        const p = tag("p", "");
        const doc = world.data[key];
        p.append(
          link(key),
          tag(
            "small",
            `${key === "ports" ? "Archived" : "Fetched"} ${doc.fetched}${doc.reportDate ? " · Report " + doc.reportDate : ""}`,
          ),
        );
        if (doc.withheld)
          p.append(tag("small", "Records excluded by knowledge cutoff"));
        if (doc.archive)
          p.append(tag("small", `Retrieved from archive: ${doc.archive}`));
        if (doc.changes) p.append(tag("small", doc.changes));
        if (key === "ports")
          p.append(
            tag(
              "small",
              "Archive deduplicated, shared numbers qualified and coordinates rounded.",
            ),
          );
        return p;
      }),
    );
  }
  function recordButton(node, description) {
    const b = tag("button", node.name);
    b.append(tag("small", description));
    b.dataset.id = node.id;
    b.setAttribute("aria-pressed", String(node.id === selected));
    b.onclick = () => pick(node.id, true);
    return b;
  }
  function catalog() {
    const scope = $("scope").value;
    const q = $("search").value.toLowerCase().trim();
    const groups = {
      company: world.nodes.filter((n) => n.kind === "company"),
      linked: world.vessels.filter((n) => n.links.length),
    };
    const rows = (groups[scope] ?? world[scope]).filter(
      (n) => !q || n.search.includes(q),
    );
    write("count", `${rows.length.toLocaleString()} records`);
    const list = $("records");
    list.replaceChildren();
    list.scrollTop = 0;
    function more(offset) {
      for (const n of rows.slice(offset, offset + 60)) {
        const button = recordButton(n, `${n.id}${n.listed ? " · UK" : ""}`);
        if (n.listed) button.className = "gold";
        list.append(button);
      }
      if (rows.length > offset + 60) {
        const button = tag("button", "More records ↓");
        button.onclick = () => {
          button.remove();
          more(offset + 60);
        };
        list.append(button);
      }
    }
    more(0);
    if (!rows.length) list.append(tag("p", "No matches in this group."));
  }
  function showPosition(v) {
    const fix = world.location(v, time);
    if (!fix) return tag("p", "No AIS position at this cutoff.");
    const { lat, lon, epoch, within25Km } = fix;
    const p = tag("p", `${lat.toFixed(5)}°, ${lon.toFixed(5)}°`);
    for (const gap of v.breaks.values()) {
      if (gap.to > time) continue;
      const note = tag(
        "small",
        `Track break · ${gap.km.toFixed(1)} km between reports ${gap.seconds} s apart · ${utc(gap.to)}`,
      );
      note.className = "gold";
      p.append(note);
    }
    p.append(
      tag(
        "small",
        `${utc(epoch)} · ${Math.floor((time - epoch) / 60)} min before cutoff`,
      ),
    );
    if (within25Km) {
      const { port, distanceKm } = within25Km;
      const b = tag("button", `${distanceKm.toFixed(1)} km from ${port.name}`);
      b.onclick = () => pick(port.id, true);
      p.append(
        b,
        tag("small", "Nearest indexed port within 25 km · proximity only"),
      );
    }
    return p;
  }
  function listing(row) {
    const p = tag(
      "p",
      `${row.reference} · designated ${row.date || "date unknown"} · flag ${row.flag || "unreported"}`,
    );
    p.append(tag("small", `UK reason excerpt: “${row.reason}”`));
    return p;
  }
  function details() {
    const node = world.byId.get(selected);
    write("identity", node.id);
    write("name", node.name);
    const box = $("details");
    box.replaceChildren();
    if (node.kind === "vessel") {
      if (node.aliases.length)
        box.append(tag("p", `Other source names: ${node.aliases.join(" / ")}`));
      if (node.mmsi)
        box.append(
          tag(
            "small",
            `${node.type} · MMSI ${node.mmsi} · ${node.points.length} fixes`,
          ),
        );
      box.append(showPosition(node), ...node.listings.map(listing));
    }
    if (node.kind === "designation") box.append(listing(node.record));
    if (node.kind === "port")
      box.append(tag("p", `${node.country} · ${node.lat}°, ${node.lon}°`));
    $("focus").disabled = !locatable(node);
  }
  function locatable(node) {
    if (node.kind === "port") return $("ports").checked;
    return (
      node.kind === "vessel" &&
      (!$("only").checked || node.listed) &&
      !!trackAt(node.points, time)
    );
  }
  function drawMap() {
    map.draw({
      vessels: $("only").checked ? world.matches : world.tracks,
      ports: $("ports").checked ? world.ports : [],
      selected,
      time,
    });
  }
  function display() {
    $("map").hidden = graphMode;
    $("graph").hidden = !graphMode;
    $("geo").setAttribute("aria-pressed", String(!graphMode));
    $("network").setAttribute("aria-pressed", String(graphMode));
    $("reset").disabled = graphMode;
    const note = graphMode
      ? "Documentary connections · traversal works in either direction. A shared regime does not imply cooperation."
      : "Baltic AIS · cyan: other reports · amber: UK IMO match · lilac: ports. Zoom into clusters. Last reports persist until the next fix.";
    write(
      "caption",
      note +
        " Replay changes AIS and derived distances only. Listings and links reflect source snapshots.",
    );
    if (graphMode)
      graph.draw({
        nodes: world.nodes,
        edges: route?.edges.length ? route.edges : view.edges,
        selected,
        path: route?.ids ?? [],
      });
    else drawMap();
  }
  function paths() {
    const { byId } = world;
    route = origin ? view.index.shortest(origin, selected) : null;
    write("pin", origin ? "Clear path origin" : "Start path here");
    write(
      "origin",
      origin ? `From ${byId.get(origin).name} · select a destination` : "",
    );
    const filters = [];
    if (query.time != null) filters.push("Dated edges by " + utc(query.time));
    if (query.knownAt != null)
      filters.push("Sources fetched by " + utc(query.knownAt));
    if (origin && !route) filters.push("No path in the included evidence.");
    if (route)
      for (const e of route.edges)
        filters.push(
          `${byId.get(e.from).name} → ${e.relation} → ${byId.get(e.to).name}\n${e.reference}`,
        );
    write("route", filters.join("\n\n"));
    showLinks();
  }
  function showLinks() {
    const { byId } = world;
    const incident = view.index.neighbors(selected);
    const list = $("relations");
    list.replaceChildren(tag("small", `${incident.length} direct links`));
    for (const e of incident) {
      const other = byId.get(e.from === selected ? e.to : e.from);
      list.append(
        recordButton(
          other,
          `${e.from === selected ? "→" : "←"} ${e.relation} · ${e.reference}`,
        ),
      );
    }
  }
  function pick(id, center = false) {
    if (!world.byId.has(id)) return;
    selected = id;
    for (const b of $("records").querySelectorAll("[data-id]"))
      b.setAttribute("aria-pressed", String(id === b.dataset.id));
    details();
    paths();
    display();
    if (center && !graphMode && !$("focus").disabled) map.focus(id);
    $("inspector").scrollTop = 0;
  }
  function evidence() {
    query.includeRegimes = $("regimes").checked;
    query.proximity = $("proximity").checked;
    query.excludeSources = [];
    if ($("ignore").checked) query.excludeSources.push("registry");
    if ($("noList").checked) query.excludeSources.push("sanctions");
    view = evidenceView(world, { ...query, positionTime: time });
    paths();
    display();
  }
  function seek(t, installing = false) {
    time = t;
    clock.value = t;
    write("moment", world.stats.fixes ? utc(t) : "No fixes");
    details();
    if (installing) return;
    if (query.proximity) evidence();
    else if (!graphMode) drawMap();
  }
  function pause() {
    cancelAnimationFrame(playing);
    playing = 0;
    write("play", "Replay");
  }
  function replay() {
    if (playing) return pause();
    following = false;
    const { first, last } = world.stats;
    const start = time >= last ? first : Math.max(first, time);
    const begin = performance.now();
    let previous = -Infinity;
    write("play", "Pause");
    function tick(now) {
      if (now - previous < 80) {
        playing = requestAnimationFrame(tick);
        return;
      }
      previous = now;
      seek(
        Math.min(
          last,
          start + (Math.max(0, now - begin) * (last - first)) / 30000,
        ),
      );
      if (time >= last) pause();
      else playing = requestAnimationFrame(tick);
    }
    playing = requestAnimationFrame(tick);
  }
  function prepareSearch(next) {
    for (const n of next.nodes)
      n.search = [
        n.name,
        n.id,
        n.mmsi,
        n.country,
        ...(n.aliases ?? []),
        ...(n.listings ?? []).flatMap((r) => [r.reference, r.flag]),
      ]
        .join(" ")
        .toLowerCase();
  }
  function retainSelection() {
    if (!world.byId.has(selected))
      selected = (world.matches[0] ?? world.tracks[0] ?? world.vessels[0]).id;
    if (!world.byId.has(origin)) origin = null;
  }
  function install(data) {
    const next = buildMaritimeWorld(snapshotAt(data, query.knownAt));
    requireField(next.vessels.length, "Empty vessel inventory");
    prepareSearch(next);
    pause();
    world = next;
    retainSelection();
    const { first, last, matched } = world.stats;
    if (!matched && $("scope").value === "matches") $("scope").value = "tracks";
    const cutoff = following ? last : time;
    clock.min = Math.min(first ?? 0, cutoff);
    clock.max = Math.max(last ?? 0, cutoff);
    $("play").disabled = clock.disabled = first === last;
    inventory();
    catalog();
    seek(cutoff, true);
    evidence();
  }
  $("scope").onchange = catalog;
  $("search").oninput = catalog;
  $("pin").onclick = () => {
    origin = origin ? null : selected;
    paths();
    display();
  };
  $("proximity").onchange =
    $("ignore").onchange =
    $("regimes").onchange =
    $("noList").onchange =
      evidence;
  $("network").onclick = () => {
    graphMode = true;
    display();
  };
  $("geo").onclick = () => {
    graphMode = false;
    display();
  };
  $("ports").onchange = $("only").onchange = () => {
    details();
    display();
  };
  $("focus").onclick = () => {
    graphMode = false;
    display();
    map.focus(selected);
  };
  $("reset").onclick = () => map.reset();
  $("earth").onclick = () => {
    graphMode = false;
    display();
    map.world();
  };
  $("play").onclick = replay;
  clock.oninput = () => {
    pause();
    following = false;
    seek(Number(clock.value));
  };
  $("latest").onclick = () => {
    pause();
    following = true;
    seek(world.stats.last);
  };
  $("export").onclick = () => {
    const a = tag("a", "");
    const evidence = {
      selected,
      origin,
      route,
      cutoff: time,
      query: {
        ...query,
        from: origin ?? selected,
        to: origin ? selected : null,
      },
      data: world.data,
    };
    a.href = URL.createObjectURL(
      new Blob([JSON.stringify(evidence)], { type: "application/json" }),
    );
    a.download = "observatory-evidence.json";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  };
  install(data);
  write("sync", "EMBEDDED SNAPSHOT");
  if (query.knownAt != null) {
    write("sync", "FROZEN · known by " + utc(query.knownAt));
    return;
  }
  if (
    location.protocol !== "http:" ||
    !["127.0.0.1", "localhost"].includes(location.hostname)
  )
    return;
  let tagValue,
    warning = "";
  async function refresh() {
    try {
      const response = await fetch("/snapshots.json", {
        headers: tagValue ? { "If-None-Match": tagValue } : {},
        cache: "no-store",
        signal: AbortSignal.timeout(10000),
      });
      if (response.status !== 304) {
        if (!response.ok) throw Error(`HTTP ${response.status}`);
        const updated = await response.json();
        install(updated);
        tagValue = response.headers.get("etag");
        warning = Object.entries(updated.errors ?? {})
          .map(([k, v]) => `${k}: ${v}`)
          .join(" · ");
      }
      write("sync", `LOCAL FEED · checked ${utc(Date.now() / 1000)}`);
      write("alert", warning);
    } catch (error) {
      write("sync", "FEED UNAVAILABLE");
      write("alert", `Keeping last snapshot · ${error.message}`);
    }
    setTimeout(refresh, 15000);
  }
  refresh();
}
