// Shared by the plot and its key. The dark midpoint keeps small marks legible.
function markColor(t) {
  const green = [37, 108, 96],
    slate = [54, 70, 81],
    copper = [179, 67, 24];
  const [from, to] = t < 0.5 ? [green, slate] : [slate, copper];
  const u = t < 0.5 ? t * 2 : t * 2 - 1;
  return `rgb(${from.map((v, i) => Math.round(v + u * (to[i] - v)))})`;
}

function createStage(canvas, land, onPick) {
  const ctx = canvas.getContext("2d", { alpha: false });
  const earth = document.createElement("canvas");
  const map = earth.getContext("2d");
  const tau = Math.PI * 2,
    rad = tau / 360;
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  let w, h, dpr, cx, cy, scale, yaw, pitch, zoom, frame, cached;
  let c,
    s,
    a,
    b,
    pending,
    drag,
    flight,
    hovered = -1;
  let px, py, depth, opacity, next;
  const heads = new Int32Array(128);

  function sphere([lon, lat]) {
    const r = Math.cos(lat * rad);
    return [
      r * Math.sin(lon * rad),
      Math.sin(lat * rad),
      r * Math.cos(lon * rad),
    ];
  }
  const shores = land.map((poly) => poly.map((ring) => ring.map(sphere)));
  const grid = [];
  for (let lon = -180; lon < 180; lon += 15)
    grid.push(Array.from({ length: 91 }, (_, i) => sphere([lon, 2 * i - 90])));
  for (let lat = -75; lat <= 75; lat += 15)
    grid.push(Array.from({ length: 181 }, (_, i) => sphere([2 * i, lat])));

  const palette = Array.from({ length: 128 }, (_, i) => markColor(i / 127));

  function front([x, y, z]) {
    return (s * x + c * z) * a + b * y >= 0;
  }

  // Begin on the hidden side when possible. Connect each visible coastline
  // along the limb so a crossing never draws a chord through the ocean.
  function trace(points, closed) {
    const start = closed
      ? Math.max(
          0,
          points.findIndex((p) => !front(p)),
        )
      : 0;
    let pen = false,
      first,
      last;
    function endRun() {
      if (closed && pen)
        map.arc(cx, cy, scale, last, first, Math.sin(first - last) < 0);
      pen = false;
    }
    for (let i = 0; i < points.length; ++i) {
      const p = points[(start + i) % points.length];
      if (!front(p)) {
        endRun();
        continue;
      }
      const [x, y, z] = p;
      const u = c * x - s * z,
        v = b * (s * x + c * z) - a * y;
      if (closed) last = Math.atan2(v, u);
      if (pen) map.lineTo(cx + scale * u, cy + scale * v);
      else {
        first = last;
        map.moveTo(cx + scale * u, cy + scale * v);
      }
      pen = true;
    }
    if (!front(points[start])) endRun();
  }

  function paintEarth() {
    earth.width = canvas.width;
    earth.height = canvas.height;
    map.setTransform(dpr, 0, 0, dpr, 0, 0);
    map.beginPath();
    map.arc(cx, cy, scale, 0, tau);
    map.fillStyle = "#e4efef";
    map.fill();
    map.fillStyle = "#bccab3";
    map.strokeStyle = "#667e71";
    map.lineWidth = 0.8;
    for (const poly of shores) {
      map.beginPath();
      for (const ring of poly) trace(ring, true);
      map.fill("evenodd");
      map.stroke();
    }
    map.beginPath();
    for (const line of grid) trace(line, false);
    map.strokeStyle = "#45696240";
    map.stroke();
    map.beginPath();
    map.arc(cx, cy, scale, 0, tau);
    map.strokeStyle = "#647e77";
    map.lineWidth = 1;
    map.stroke();
  }

  function project() {
    const { x, y, z, visible, globe } = frame;
    if (px?.length !== x.length) {
      px = new Float32Array(x.length);
      py = new Float32Array(x.length);
      depth = new Float32Array(x.length);
      opacity = new Float32Array(x.length);
      next = new Int32Array(x.length);
    }
    heads.fill(-1);
    opacity.fill(0);
    for (let i = 0; i < x.length; ++i) {
      if (!visible[i]) continue;
      const back = s * x[i] + c * z[i];
      const d = (depth[i] = a * back + b * y[i]);
      if (globe === 1 && d < 0) continue;
      px[i] = cx + scale * (c * x[i] - s * z[i]);
      py[i] = cy - scale * (a * y[i] - b * back);
      const alpha = clamp(0.76 + 0.24 * d, 0.35, 1);
      opacity[i] = d < 0 ? alpha * (1 - globe) : alpha + (1 - alpha) * globe;
      // On the globe, keep larger events above clusters of small events.
      const bucket =
        globe === 1
          ? Math.round(frame.radius[i] * 9)
          : clamp(Math.floor(64 + 36 * d), 0, 127);
      next[i] = heads[bucket];
      heads[bucket] = i;
    }
  }

  // Keep the highest-priority mark per screen cell without changing the data filter.
  function declutter() {
    const occupied = new Set();
    const columns = Math.ceil(w / 12);
    for (let k = heads.length - 1; k >= 0; --k) {
      for (let i = heads[k]; i >= 0; i = next[i]) {
        if (outside(i, 0)) continue;
        const key = Math.floor(px[i] / 12) + columns * Math.floor(py[i] / 12);
        if (occupied.has(key) && i !== frame.selected && i !== frame.pinned)
          opacity[i] = 0;
        occupied.add(key);
      }
    }
  }
  function outside(i, r) {
    return px[i] < -r || px[i] > w + r || py[i] < -r || py[i] > h + r;
  }
  function edgeVisible(i, j, fading) {
    if (!opacity[i] || !opacity[j]) return false;
    if (!frame.globe) return true;
    const behind = depth[i] < 0 || depth[j] < 0;
    return behind === fading;
  }
  function connections(fading) {
    for (const highlight of [false, true]) {
      ctx.beginPath();
      for (const [i, j] of frame.links) {
        if (!edgeVisible(i, j, fading)) continue;
        if ((i === frame.selected || j === frame.selected) !== highlight)
          continue;
        ctx.moveTo(px[i], py[i]);
        ctx.lineTo(px[j], py[j]);
      }
      ctx.strokeStyle = highlight ? "#914522" : "#46645c55";
      ctx.lineWidth = highlight ? 1.5 : 0.85;
      ctx.stroke();
    }
  }

  function marker(i) {
    const r = frame.radius[i];
    if (!opacity[i] || outside(i, r)) return;
    ctx.globalAlpha = opacity[i];
    ctx.beginPath();
    ctx.arc(px[i], py[i], r, 0, tau);
    ctx.fillStyle = palette[Math.round(frame.tone[i] * 127)];
    ctx.fill();
    if (r > 2) {
      ctx.strokeStyle = "#fffef9";
      ctx.lineWidth = 0.85;
      ctx.stroke();
    }
  }
  function markers() {
    for (const head of heads) {
      for (let i = head; i >= 0; i = next[i]) marker(i);
    }
    ctx.globalAlpha = 1;
  }

  function axes() {
    const len = Math.min(45, w * 0.1, h * 0.1);
    const vectors = [
      [c, b * s],
      [0, -a],
      [-s, b * c],
    ];
    ctx.save();
    ctx.translate(len + 18, h - len - 19);
    ctx.globalAlpha = 1 - frame.globe;
    ctx.font = "11px system-ui";
    ctx.textBaseline = "middle";
    frame.axes.forEach((name, i) => {
      const [u, v] = vectors[i];
      ctx.beginPath();
      ctx.moveTo(0, 0);
      ctx.lineTo(len * u, len * v);
      ctx.strokeStyle = ctx.fillStyle = ["#23594d", "#414557", "#914522"][i];
      ctx.stroke();
      ctx.fillText(name, len * u + 4, len * v + (v > 0 ? 8 : -8), w * 0.28);
    });
    ctx.restore();
  }

  function selection(i, pinned, label) {
    if (!opacity[i] || outside(i, 0)) return;
    marker(i);
    const x = px[i],
      y = py[i],
      r = frame.radius[i] + 5;
    ctx.globalAlpha = 1;
    ctx.beginPath();
    if (pinned) ctx.rect(x - r, y - r, 2 * r, 2 * r);
    else ctx.arc(x, y, r, 0, tau);
    ctx.lineWidth = 4;
    ctx.strokeStyle = "#fffef9";
    ctx.stroke();
    ctx.lineWidth = 1.5;
    ctx.strokeStyle = pinned ? "#914522" : "#222529";
    ctx.stroke();
    if (!label) return;
    const text = frame.labels[i];
    ctx.font = "600 12px system-ui";
    const width = Math.min(w - 16, ctx.measureText(text).width + 20);
    const left = clamp(x - width / 2, 8, w - 8 - width);
    const top = y > r + 42 ? y - r - 34 : y + r + 8;
    ctx.fillStyle = "#222529";
    ctx.fillRect(left, top, width, 26);
    ctx.fillStyle = "#fffef9";
    ctx.fillText(text, left + 10, top + 17, width - 20);
  }

  function overlay() {
    if (frame.links.length) {
      connections(false);
      if (frame.globe > 0 && frame.globe < 1) {
        ctx.globalAlpha = 1 - frame.globe;
        connections(true);
        ctx.globalAlpha = 1;
      }
    }
    markers();
    selection(frame.pinned, true, false);
    selection(frame.selected, false, !opacity[hovered]);
    if (opacity[hovered]) selection(hovered, false, true);
  }

  function draw(value) {
    frame = value;
    if (!frame || w < 40 || h < 40) return;
    c = Math.cos(yaw);
    s = Math.sin(yaw);
    a = Math.cos(pitch);
    b = Math.sin(pitch);
    scale = Math.min(w, h) * (0.35 + 0.11 * frame.globe) * zoom;
    ctx.fillStyle = "#fffef9";
    ctx.fillRect(0, 0, w, h);
    if (frame.globe > 0) {
      const key = `${yaw}/${pitch}/${scale}`;
      if (key !== cached) {
        paintEarth();
        cached = key;
      }
      ctx.globalAlpha = frame.globe;
      ctx.drawImage(earth, 0, 0, w, h);
      ctx.globalAlpha = 1;
    }
    if (frame.globe < 1) axes();
    project();
    if (frame.declutter) declutter();
    overlay();
  }

  function resize() {
    w = canvas.clientWidth;
    h = canvas.clientHeight;
    cx = w / 2;
    cy = h / 2;
    dpr = Math.min(2, window.devicePixelRatio || 1);
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    cached = null;
    draw(frame);
  }
  function redraw() {
    if (!pending)
      pending = requestAnimationFrame(() => {
        pending = null;
        draw(frame);
      });
  }
  function reset() {
    cancelAnimationFrame(flight);
    yaw = -22 * rad;
    pitch = 18 * rad;
    zoom = 1;
    draw(frame);
  }
  function focus(i, initial = false) {
    if (!frame?.globe || !Number.isFinite(frame.x[i])) return;
    cancelAnimationFrame(flight);
    const { x, y, z } = frame;
    const start = performance.now(),
      lon = yaw,
      lat = pitch;
    const delta = Math.atan2(x[i], z[i]) - lon;
    const dx = Math.atan2(Math.sin(delta), Math.cos(delta));
    const dy = Math.atan2(y[i], Math.hypot(x[i], z[i])) - lat;
    const instant =
      initial || matchMedia("(prefers-reduced-motion: reduce)").matches;
    function rotate(now) {
      const t = instant ? 1 : clamp((now - start) / 480, 0, 1);
      const ease = t * t * (3 - 2 * t);
      yaw = lon + ease * dx;
      pitch = lat + ease * dy;
      draw(frame);
      if (t < 1) flight = requestAnimationFrame(rotate);
    }
    if (instant) rotate(start);
    else flight = requestAnimationFrame(rotate);
  }
  function pick(x, y) {
    if (!px) return -1;
    let best = Infinity,
      hit = -1;
    for (let i = 0; i < px.length; ++i) {
      if (!opacity[i]) continue;
      const d = (px[i] - x) ** 2 + (py[i] - y) ** 2;
      if (d > Math.max(9, frame.radius[i] + 3) ** 2) continue;
      const score = d - depth[i] * 0.01;
      if (score < best) {
        best = score;
        hit = i;
      }
    }
    return hit;
  }
  function hover(i) {
    if (hovered === i) return;
    hovered = i;
    canvas.style.cursor = i < 0 ? "grab" : "pointer";
    redraw();
  }
  function magnify(factor) {
    hover(-1);
    zoom = clamp(zoom * factor, 0.45, 5);
    redraw();
  }
  canvas.addEventListener("keydown", (e) => {
    const movement = {
      ArrowLeft: [-1, 0],
      ArrowRight: [1, 0],
      ArrowUp: [0, 1],
      ArrowDown: [0, -1],
    }[e.key];
    if (!movement) return;
    e.preventDefault();
    cancelAnimationFrame(flight);
    hover(-1);
    yaw += (movement[0] * rad * 10) / zoom;
    pitch = clamp(pitch + (movement[1] * rad * 10) / zoom, -tau / 4, tau / 4);
    redraw();
  });
  canvas.addEventListener("pointerleave", () => hover(-1));
  canvas.style.touchAction = "none";
  canvas.style.cursor = "grab";
  canvas.addEventListener("pointerdown", (e) => {
    if (!e.isPrimary || e.button !== 0) return;
    hover(-1);
    cancelAnimationFrame(flight);
    canvas.setPointerCapture(e.pointerId);
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY, yaw, pitch };
    canvas.style.cursor = "grabbing";
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!drag && e.pointerType === "mouse")
      return hover(pick(e.offsetX, e.offsetY));
    if (drag?.id !== e.pointerId) return;
    const dx = e.clientX - drag.x,
      dy = e.clientY - drag.y;
    if (!drag.moved && Math.hypot(dx, dy) < 4) return;
    drag.moved = true;
    yaw = drag.yaw - dx / scale;
    pitch = clamp(drag.pitch + dy / scale, -tau / 4, tau / 4);
    redraw();
  });
  canvas.addEventListener("pointerup", (e) => {
    if (drag?.id === e.pointerId && !drag.moved)
      onPick(pick(e.offsetX, e.offsetY));
  });
  canvas.addEventListener("lostpointercapture", () => {
    drag = null;
    canvas.style.cursor = "grab";
  });
  canvas.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      magnify(Math.exp(-e.deltaY * (e.deltaMode ? 0.04 : 0.0015)));
    },
    { passive: false },
  );
  reset();
  resize();
  new ResizeObserver(resize).observe(canvas);
  return {
    draw,
    reset,
    focus,
    magnify,
    png: () => canvas.toDataURL("image/png"),
  };
}
