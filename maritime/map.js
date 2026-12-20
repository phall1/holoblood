function createMaritimeMap(canvas, land, onPick) {
  const ctx = canvas.getContext("2d");
  const chart = document.createElement("canvas");
  const sea = chart.getContext("2d");
  const cyan = "#52e4ee", amber = "#ffbe60", portColor = "#b1b9e6";
  const ink = "#061019", mono = "11px ui-monospace, monospace";
  const clamp = (n, lo, hi) => Math.min(hi, Math.max(lo, n));
  const wrap = x => x - Math.floor(x);
  const nearest = (x, center) => x + Math.round(center - x);
  const east = lon => (lon + 180) / 360;
  const south = lat => 0.5 - Math.asinh(Math.tan(clamp(lat, -85.05113, 85.05113) * Math.PI / 180)) / (2 * Math.PI);
  const latitude = y => Math.atan(Math.sinh(Math.PI * (1 - 2 * y))) * 180 / Math.PI;
  let width = 0, height = 0, ratio = 1, scale = 1, cx = .5, cy = .5;
  let dirty = true, fitted = false, automatic = true, pendingFocus = null;
  let data = {}, hits = [], frame = 0;

  // Keep coast geometry in world coordinates. Only rebuild the raster on camera changes.
  const coast = new Path2D();
  for (const polygon of land || []) {
    for (const ring of polygon) {
      ring.forEach(([lon, lat], i) => {
        if (i) coast.lineTo(east(lon), south(lat));
        else coast.moveTo(east(lon), south(lat));
      });
      coast.closePath();
    }
  }

  // A full longitude wrap must fit even on tall, narrow screens.
  const zoomLimit = size => clamp(size, Math.max(1, width), Math.max(width, 1048576));

  function camera(x, y, size) {
    cx = wrap(x);
    cy = clamp(y, 0, 1);
    scale = zoomLimit(size);
    dirty = true;
  }

  function resize() {
    const w = canvas.clientWidth, h = canvas.clientHeight;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (!w || !h) return false;
    if (w === width && h === height && ratio === dpr) return true;
    width = w;
    height = h;
    ratio = dpr;
    chart.width = canvas.width = Math.round(w * ratio);
    chart.height = canvas.height = Math.round(h * ratio);
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    if (automatic) fitted = false;
    camera(cx, cy, scale);
    return true;
  }

  function fit(ships) {
    // Cut the world at its largest empty longitude gap, including across ±180°.
    const xs = ships.map(s => s.x).sort((a, b) => a - b);
    let gap = xs[0] + 1 - xs[xs.length - 1], left = xs[0];
    let top = 1, bottom = 0;
    for (let i = 1; i < xs.length; i++) {
      const distance = xs[i] - xs[i - 1];
      if (distance > gap) {
        gap = distance;
        left = xs[i];
      }
    }
    for (const ship of ships) {
      top = Math.min(top, ship.y);
      bottom = Math.max(bottom, ship.y);
    }
    const span = 1 - gap;
    camera(left + span / 2, (top + bottom) / 2,
      Math.min(width * .78 / span, height * .72 / (bottom - top), 32768));
    fitted = true;
  }

  function grid(step, vertical, start, end) {
    const suffix = vertical ? ["W", "E"] : ["S", "N"];
    for (let i = Math.ceil(start / step); i <= end / step; i++) {
      const n = i * step;
      const value = vertical ? n - 360 * Math.floor((n + 180) / 360) : n;
      const label = `${+Math.abs(value).toFixed(3)}°${value ? suffix[+(value > 0)] : ""}`;
      if (vertical) {
        const x = width / 2 + (east(n) - cx) * scale;
        sea.moveTo(x, 0);
        sea.lineTo(x, height);
        sea.fillText(label, x + 5, 15);
      } else {
        const y = height / 2 + (south(n) - cy) * scale;
        sea.moveTo(0, y);
        sea.lineTo(width, y);
        if (y > 32) sea.fillText(label, 7, y - 5);
      }
    }
  }

  function background() {
    const left = cx - width / (2 * scale), top = cy - height / (2 * scale);
    sea.setTransform(ratio, 0, 0, ratio, 0, 0);
    sea.fillStyle = ink;
    sea.fillRect(0, 0, width, height);
    sea.save();
    sea.scale(scale, scale);
    sea.translate(-left, -top);
    sea.fillStyle = "#122735";
    sea.strokeStyle = "#365564";
    sea.lineWidth = 1 / scale;
    sea.lineJoin = "round";
    for (let i = Math.floor(left); i <= left + width / scale; i++) {
      sea.save();
      sea.translate(i, 0);
      sea.fill(coast, "evenodd");
      sea.stroke(coast);
      sea.restore();
    }
    sea.restore();
    const step = [.05, .1, .25, .5, 1, 2, 5, 10, 15, 30, 45, 90].find(s => s * scale >= 36000) || 90;
    sea.beginPath();
    sea.font = "10px ui-monospace, monospace";
    sea.fillStyle = "#567483";
    sea.strokeStyle = "#709eae20";
    grid(step, true, left * 360 - 180, (left + width / scale) * 360 - 180);
    grid(step, false, latitude(Math.min(1, top + height / scale)), latitude(Math.max(0, top)));
    sea.stroke();
    dirty = false;
  }

  function observations(vessels, cutoff) {
    const ships = [];
    for (const vessel of vessels) {
      const p = vessel.points;
      let lo = 0, hi = p.length;
      while (lo < hi) {
        const mid = (lo + hi) >>> 1;
        if (p[mid][0] <= cutoff) lo = mid + 1;
        else hi = mid;
      }
      if (!lo) continue;
      const [stamp, lon, lat] = p[lo - 1];
      ships.push({item: vessel, index: lo - 1, stamp, x: wrap(east(lon)), y: south(lat),
        color: vessel.listed ? amber : cyan});
    }
    return ships;
  }

  function visible(items) {
    const result = [];
    for (const point of items) {
      const py = height / 2 + (point.y - cy) * scale;
      if (py < -16 || py > height + 16) continue;
      const x = width / 2 + (nearest(point.x, cx) - cx) * scale;
      const start = x + Math.ceil((-16 - x) / scale) * scale;
      for (let px = start; px <= width + 16; px += scale) {
        if (px >= -16) result.push({...point, px, py});
      }
    }
    return result;
  }

  function cluster(points, cell) {
    if (!cell) return points;
    const groups = new Map();
    for (const p of points) {
      const key = `${Math.floor(p.px / cell)},${Math.floor(p.py / cell)}`;
      const group = groups.get(key);
      if (!group) groups.set(key, {...p, count: 1});
      else {
        group.count++;
        group.px += (p.px - group.px) / group.count;
        group.py += (p.py - group.py) / group.count;
        if (p.item.listed) group.color = amber;
      }
    }
    return Array.from(groups.values());
  }

  function trail(p, selected) {
    const points = p.item.points;
    const stop = Math.max(0, p.index - (selected ? 4096 : 64));
    let x = p.px;
    ctx.beginPath();
    ctx.moveTo(x, p.py);
    for (let i = p.index - 1; i >= stop; i--) {
      const step = (points[i][1] - points[i + 1][1]) / 360;
      x += (step - Math.round(step)) * scale;
      const y = height / 2 + (south(points[i][2]) - cy) * scale;
      if (p.item.breaks?.has(i + 1)) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.strokeStyle = p.color + (selected ? "ce" : "52");
    ctx.lineWidth = selected ? 2 : 1;
    ctx.stroke();
  }

  function marker(p) {
    const {px: x, py: y, color, count} = p;
    ctx.fillStyle = color;
    ctx.strokeStyle = ink;
    ctx.lineWidth = 2;
    ctx.beginPath();
    if (count > 1) {
      const label = count > 999 ? "1k+" : String(count);
      ctx.arc(x, y, label.length > 2 ? 14 : 11, 0, 2 * Math.PI);
      ctx.fill();
      ctx.stroke();
      ctx.fillStyle = ink;
      ctx.textAlign = "center";
      ctx.fillText(label, x, y + 4);
      ctx.textAlign = "left";
    } else if (p.port) {
      ctx.moveTo(x, y - 5);
      ctx.lineTo(x + 5, y);
      ctx.lineTo(x, y + 5);
      ctx.lineTo(x - 5, y);
      ctx.closePath();
      ctx.fillStyle = ink;
      ctx.strokeStyle = color;
      ctx.lineWidth = 1.5;
      ctx.fill();
      ctx.stroke();
    } else {
      ctx.arc(x, y, p.item.listed ? 5 : 4, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    }
    hits.push(p);
  }

  function highlight(p) {
    marker(p);
    ctx.strokeStyle = p.color;
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.arc(p.px, p.py, 10, 0, Math.PI * 2);
    ctx.stroke();
    const detail = p.port ? p.item.country || "PORT" :
      new Date(p.stamp * 1000).toISOString().slice(0, 19).replace("T", " ") + " UTC";
    const name = p.item.name || p.item.id;
    const w = Math.min(width - 12, 288, Math.max(ctx.measureText(detail).width, ctx.measureText(name).width * 1.15) + 22);
    const x = clamp(p.px - w / 2, 6, width - w - 6);
    const y = p.py > 69 ? p.py - 63 : p.py + 17;
    ctx.fillStyle = "#071621f5";
    ctx.fillRect(x, y, w, 46);
    ctx.strokeStyle = p.color + "90";
    ctx.lineWidth = 1;
    ctx.strokeRect(x, y, w, 46);
    ctx.fillStyle = p.color;
    ctx.font = "bold 12px ui-monospace, monospace";
    ctx.fillText(name, x + 11, y + 18, w - 22);
    ctx.font = mono;
    ctx.fillStyle = "#c5dae2";
    ctx.fillText(detail, x + 11, y + 35, w - 22);
  }

  function updateCamera(ships, places) {
    if (!fitted && automatic && ships.length) fit(ships);
    if (pendingFocus == null) return;
    const matches = p => p.item.id === pendingFocus;
    const target = ships.find(matches) || places.find(matches);
    if (!target) return;
    camera(target.x, target.y, Math.max(scale, 32768));
    automatic = false;
    pendingFocus = null;
  }

  function overlay(ships, places, selected) {
    const active = [];
    const ordinary = p => {
      if (p.item.id !== selected) return true;
      active.push(p);
      return false;
    };
    const dots = visible(ships).filter(ordinary);
    const cell = scale < 4096 || (dots.length > 500 && scale < 524288) ? 32 : 0;
    const groups = cluster(dots, cell);
    if (groups.length < 300) groups.forEach(p => { if (!p.count || p.count === 1) trail(p, false); });
    const portsInView = visible(places).filter(ordinary);
    active.forEach(p => { if (!p.port) trail(p, true); });
    cluster(portsInView, scale < 8192 ? 42 : 0).forEach(marker);
    groups.forEach(marker);
    active.forEach(highlight);
  }

  function render() {
    frame = 0;
    if (!resize()) return;
    const {vessels = [], ports = [], selected, time} = data;
    const ships = observations(vessels, time ?? Infinity);
    const places = ports.map(item => ({item, port: true, color: portColor, x: east(item.lon), y: south(item.lat)}));
    updateCamera(ships, places);
    if (dirty) background();
    ctx.drawImage(chart, 0, 0, width, height);
    ctx.font = mono;
    hits = [];
    overlay(ships, places, selected);
  }

  function schedule() {
    if (!frame) frame = requestAnimationFrame(render);
  }

  function move(x, y, size) {
    pendingFocus = null;
    automatic = false;
    camera(x, y, size);
    schedule();
  }

  function zoom(x, y, factor) {
    const next = zoomLimit(scale * factor);
    const delta = 1 / scale - 1 / next;
    move(cx + (x - width / 2) * delta, cy + (y - height / 2) * delta, next);
  }

  function pick(x, y) {
    let best, distance = 17;
    for (const p of hits) {
      const d = Math.hypot(x - p.px, y - p.py);
      if (d <= distance) {
        best = p;
        distance = d;
      }
    }
    if (!best) return;
    if (best.count > 1) {
      move(cx + (best.px - width / 2) / scale, cy + (best.py - height / 2) / scale, scale * 3);
    } else onPick(best.item.id);
  }

  const pointers = new Map();
  let tap;
  const position = e => {
    const rect = canvas.getBoundingClientRect();
    return {x: e.clientX - rect.left, y: e.clientY - rect.top};
  };
  canvas.style.touchAction = "none";
  canvas.style.cursor = "grab";
  canvas.addEventListener("wheel", e => {
    e.preventDefault();
    const {x, y} = position(e);
    const delta = e.deltaY * (e.deltaMode ? 16 : 1);
    zoom(x, y, Math.exp(clamp(-delta * .0025, -.8, .8)));
  }, {passive: false});
  canvas.addEventListener("pointerdown", e => {
    if (e.button !== 0) return;
    canvas.setPointerCapture(e.pointerId);
    pointers.set(e.pointerId, position(e));
    tap = pointers.size === 1 ? position(e) : null;
    canvas.style.cursor = "grabbing";
  });
  canvas.addEventListener("pointermove", e => {
    const old = pointers.get(e.pointerId);
    if (!old) return;
    const pos = position(e);
    if (tap && Math.hypot(pos.x - tap.x, pos.y - tap.y) < 4) return;
    tap = null;
    pointers.set(e.pointerId, pos);
    const other = Array.from(pointers.values()).find(p => p !== pos);
    if (other) {
      const distance = p => Math.max(1, Math.hypot(p.x - other.x, p.y - other.y));
      zoom(other.x, other.y, distance(pos) / distance(old));
    } else move(cx + (old.x - pos.x) / scale, cy + (old.y - pos.y) / scale, scale);
  });
  function release(e) {
    if (!pointers.delete(e.pointerId)) return;
    if (!pointers.size) canvas.style.cursor = "grab";
    const point = tap;
    tap = null;
    if (point && e.type === "pointerup") pick(point.x, point.y);
  }
  for (const event of ["pointerup", "pointercancel", "lostpointercapture"]) canvas.addEventListener(event, release);
  new ResizeObserver(schedule).observe(canvas);
  schedule();
  return {
    draw(state) { data = state; schedule(); },
    focus(id) { pendingFocus = id; schedule(); },
    world() { move(.5, .42, width); },
    reset() {
      automatic = true;
      fitted = false;
      pendingFocus = null;
      camera(.5, .5, width);
      schedule();
    }
  };
}
