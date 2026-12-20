function createStage(canvas, land, onPick) {
  const ctx = canvas.getContext("2d", { alpha: false });
  const earth = document.createElement("canvas");
  const map = earth.getContext("2d");
  const tau = Math.PI * 2,
    rad = tau / 360;
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  let w, h, dpr, cx, cy, scale, yaw, pitch, zoom, frame, cached;
  let c, s, a, b, pending, drag, flight;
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

  // A small sprite strip keeps gradients and glow out of the point loop.
  const strip = document.createElement("canvas");
  strip.width = 64 * 64;
  strip.height = 64;
  const ink = strip.getContext("2d");
  for (let i = 0; i < 64; ++i) {
    const t = i / 63,
      x = i * 64 + 32;
    const rgb = `${Math.round(60 + 195 * t)},${Math.round(233 - 53 * t)},${Math.round(255 - 182 * t)}`;
    const g = ink.createRadialGradient(x, 32, 0, x, 32, 32);
    g.addColorStop(0, "#ffffff");
    g.addColorStop(0.22, `rgb(${rgb})`);
    g.addColorStop(0.48, `rgb(${rgb})`);
    g.addColorStop(0.51, `rgba(${rgb},.24)`);
    g.addColorStop(1, `rgba(${rgb},0)`);
    ink.fillStyle = g;
    ink.fillRect(x - 32, 0, 64, 64);
  }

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
    const halo = map.createRadialGradient(cx, cy, scale, cx, cy, scale * 1.18);
    halo.addColorStop(0, "#51dbff55");
    halo.addColorStop(0.19, "#25bdec20");
    halo.addColorStop(1, "#137fa600");
    map.fillStyle = halo;
    map.fillRect(0, 0, w, h);
    map.beginPath();
    map.arc(cx, cy, scale, 0, tau);
    map.fillStyle = "#0c3045";
    map.fill();
    map.fillStyle = "#246171";
    map.strokeStyle = "#6bb9bb99";
    map.lineWidth = 0.65;
    for (const poly of shores) {
      map.beginPath();
      for (const ring of poly) trace(ring, true);
      map.fill("evenodd");
      map.stroke();
    }
    map.beginPath();
    for (const line of grid) trace(line, false);
    map.strokeStyle = "#a1e7f437";
    map.stroke();
    const light = map.createRadialGradient(
      cx - scale * 0.38,
      cy - scale * 0.48,
      0,
      cx,
      cy,
      scale,
    );
    light.addColorStop(0, "#59deff24");
    light.addColorStop(0.75, "#02132568");
    light.addColorStop(0.97, "#010c1a99");
    light.addColorStop(1, "#54dfff55");
    map.beginPath();
    map.arc(cx, cy, scale, 0, tau);
    map.fillStyle = light;
    map.fill();
    map.strokeStyle = "#93edffba";
    map.lineWidth = 1.2;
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
      const bucket = clamp(Math.floor(64 + 36 * d), 0, 127);
      next[i] = heads[bucket];
      heads[bucket] = i;
    }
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
      ctx.strokeStyle = highlight ? "#ffda91c4" : "#87dcfb40";
      ctx.lineWidth = highlight ? 1.5 : 0.85;
      ctx.stroke();
    }
  }

  function markers() {
    for (const head of heads) {
      for (let i = head; i >= 0; i = next[i]) {
        const x = px[i],
          y = py[i],
          r = frame.radius[i] * 2;
        if (x < -r || x > w + r || y < -r || y > h + r) continue;
        ctx.globalAlpha = opacity[i];
        ctx.drawImage(
          strip,
          Math.round(frame.tone[i] * 63) * 64,
          0,
          64,
          64,
          x - r,
          y - r,
          2 * r,
          2 * r,
        );
      }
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
      ctx.strokeStyle = ctx.fillStyle = ["#7ae4ef", "#adbacf", "#ffd08c"][i];
      ctx.stroke();
      ctx.fillText(name, len * u + 4, len * v + (v > 0 ? 8 : -8), w * 0.28);
    });
    ctx.restore();
  }

  function selection(i) {
    if (!opacity[i]) return;
    const x = px[i],
      y = py[i],
      r = frame.radius[i] + 5;
    if (x < 0 || x > w || y < 0 || y > h) return;
    ctx.beginPath();
    ctx.arc(x, y, r, 0, tau);
    ctx.lineWidth = 1.5;
    ctx.strokeStyle = "#fff2cc";
    ctx.stroke();
    const text = frame.labels[i];
    if (!text) return;
    ctx.font = "600 12px system-ui";
    const width = Math.min(w - 16, ctx.measureText(text).width + 20);
    const left = clamp(x - width / 2, 8, w - 8 - width);
    const top = y > r + 42 ? y - r - 34 : y + r + 8;
    ctx.fillStyle = "#04121ff2";
    ctx.fillRect(left, top, width, 26);
    ctx.fillStyle = "#ffd68d";
    ctx.fillRect(left, top, 2, 26);
    ctx.fillStyle = "#f2fbff";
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
    if (depth[frame.selected] < 0) ctx.globalAlpha = 1 - frame.globe;
    selection(frame.selected);
    ctx.globalAlpha = 1;
  }

  function draw(value) {
    frame = value;
    if (!frame || w < 40 || h < 40) return;
    c = Math.cos(yaw);
    s = Math.sin(yaw);
    a = Math.cos(pitch);
    b = Math.sin(pitch);
    scale = Math.min(w, h) * (0.35 + 0.058 * frame.globe) * zoom;
    ctx.fillStyle = "#061019";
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
  function focus(i) {
    if (!frame?.globe || !Number.isFinite(frame.x[i])) return;
    cancelAnimationFrame(flight);
    const { x, y, z } = frame;
    const start = performance.now(),
      lon = yaw,
      lat = pitch;
    const delta = Math.atan2(x[i], z[i]) - lon;
    const dx = Math.atan2(Math.sin(delta), Math.cos(delta));
    const dy = Math.atan2(y[i], Math.hypot(x[i], z[i])) - lat;
    const instant = matchMedia("(prefers-reduced-motion: reduce)").matches;
    function rotate(now) {
      const t = instant ? 1 : clamp((now - start) / 480, 0, 1);
      const ease = t * t * (3 - 2 * t);
      yaw = lon + ease * dx;
      pitch = lat + ease * dy;
      draw(frame);
      if (t < 1) flight = requestAnimationFrame(rotate);
    }
    flight = requestAnimationFrame(rotate);
  }
  function pick(x, y) {
    if (!px) return;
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
    onPick(hit);
  }
  canvas.style.touchAction = "none";
  canvas.style.cursor = "grab";
  canvas.addEventListener("pointerdown", (e) => {
    if (!e.isPrimary || e.button !== 0) return;
    cancelAnimationFrame(flight);
    canvas.setPointerCapture(e.pointerId);
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY, yaw, pitch };
    canvas.style.cursor = "grabbing";
  });
  canvas.addEventListener("pointermove", (e) => {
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
    if (drag?.id === e.pointerId && !drag.moved) pick(e.offsetX, e.offsetY);
  });
  canvas.addEventListener("lostpointercapture", () => {
    drag = null;
    canvas.style.cursor = "grab";
  });
  canvas.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      zoom = clamp(
        zoom * Math.exp(-e.deltaY * (e.deltaMode ? 0.04 : 0.0015)),
        0.45,
        5,
      );
      redraw();
    },
    { passive: false },
  );
  reset();
  resize();
  new ResizeObserver(resize).observe(canvas);
  return { draw, reset, focus, png: () => canvas.toDataURL("image/png") };
}
