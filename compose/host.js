// Inlined as one module with the generated bindings and stage. No network or eval.
const el = (id) => document.getElementById(id);
const bytes = (text) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
function showFailure(error) {
  el("status").textContent = `HoloRune: ${error.message || error}`;
}
function element(tag, text) {
  const node = document.createElement(tag);
  node.textContent = text;
  return node;
}
function extent(rows, field) {
  if (!field) return [0, 1];
  const values = rows.map((row) => row[field]);
  return [Math.min(...values), Math.max(...values)];
}
function channels(engine, t, n, names) {
  engine.sample(t, "{}", false);
  const result = {};
  for (const name of names) {
    const array = engine.take(name);
    const [min, max] =
      name === "radius" ? [1, 14] : name === "tone" ? [0, 1] : [-10000, 10000];
    if (array.some((v) => !Number.isFinite(v) || v < min || v > max))
      throw Error(`${name} out of range at playhead ${t}`);
    result[name] =
      array.length === 1 ? new Float64Array(n).fill(array[0]) : array;
  }
  return result;
}
function blend(from, to, amount) {
  if (!from || amount >= 1) return to;
  const mix = (a, b) => a + (b - a) * amount;
  const result = { ...to, globe: mix(from.globe, to.globe) };
  for (const key of ["x", "y", "z", "radius", "tone"])
    result[key] = from[key].map((v, i) => mix(v, to[key][i]));
  return result;
}
async function boot(data, wasm, land) {
  initSync({ module: bytes(wasm) });
  const { spec, programs, edges } = JSON.parse(
    new TextDecoder().decode(bytes(data)),
  );
  const outputs = programs.map((source) =>
    Object.keys(JSON.parse(source).outputs),
  );
  const animated = programs.map((p) => p.includes('"op":"time"'));
  const { rows, views, metric, clock } = spec;
  const labels = rows.map((row) => row[spec.label]);
  const searchable = rows.map((row) =>
    Object.values(row).join(" ").toLowerCase(),
  );
  const [lo, hi] = extent(rows, metric);
  const [start, end] = extent(rows, clock);
  const color = rows.map((row) =>
    hi === lo || !metric ? 0.3 : (row[metric] - lo) / (hi - lo),
  );
  const size = color.map((v) => 2 + 6 * v);
  let selected = color.indexOf(Math.max(...color)),
    current = 0,
    position = 1;
  let frame,
    target,
    visible,
    playing = false,
    transition = 0,
    last = 0;
  const engine = new Runtime();
  document.title = spec.title + " · HoloRune";
  for (const id of ["title", "subtitle", "source"])
    el(id).textContent = spec[id];
  const stage = createStage(el("stage"), land, select);
  function redraw() {
    stage.draw({ ...frame, visible, selected, labels, links: edges });
  }
  function select(index) {
    if (!visible[index]) return;
    selected = index;
    inspect();
    redraw();
  }
  function inspect() {
    const active = visible[selected];
    el("focus").disabled = !active || !views[current].globe;
    el("selected").textContent =
      labels[selected] + (active ? "" : " · filtered");
    el("detail").replaceChildren(
      ...Object.entries(rows[selected]).flatMap(([k, v]) => [
        element("dt", k),
        element("dd", v === null ? "—" : String(v)),
      ]),
    );
    for (const b of el("records").querySelectorAll("button"))
      b.setAttribute(
        "aria-pressed",
        String(Number(b.dataset.index) === selected),
      );
  }
  function updateRecords(seeking = false) {
    const q = el("search").value.trim().toLowerCase();
    const cutoff = Number(el("cutoff").value);
    const now = position === 1 ? end : start + (end - start) * position;
    el("threshold").textContent = `≥ ${Number(cutoff.toPrecision(6))}`;
    el("moment").textContent = clock
      ? `${clock}: ${Number(now.toPrecision(10))}`
      : `${Math.round(position * 100)}%`;
    if (seeking && !clock) return;
    const indices = [];
    visible = rows.map((row, i) => {
      if (metric && row[metric] < cutoff) return false;
      if (clock && row[clock] > now) return false;
      if (!searchable[i].includes(q)) return false;
      indices.push(i);
      return true;
    });
    el("count").textContent = `${indices.length} / ${rows.length}`;
    const list = el("records");
    list.replaceChildren();
    let cursor = 0;
    function more() {
      const page = indices.slice(cursor, cursor + 80);
      cursor += page.length;
      for (const i of page) {
        const b = element("button", "");
        b.append(
          element("span", labels[i]),
          element("small", String(rows[i][metric || spec.id])),
        );
        b.dataset.index = i;
        b.setAttribute("aria-pressed", String(i === selected));
        b.onclick = () => {
          select(i);
          stage.focus(i);
        };
        list.append(b);
      }
      if (cursor < indices.length) {
        const b = element("button", "More records ↓");
        b.onclick = () => {
          b.remove();
          more();
        };
        list.append(b);
      }
    }
    more();
    if (!indices.length)
      list.append(element("p", "No matches. Adjust the filters or time."));
    inspect();
  }
  function sample(index, t) {
    const view = views[index];
    return {
      radius: size,
      tone: color,
      globe: Number(!!view.globe),
      axes: view.axes,
      ...channels(engine, t, rows.length, outputs[index]),
    };
  }
  function change(index) {
    stop();
    engine.load(programs[index]);
    try {
      target = sample(index, position);
    } catch (error) {
      engine.load(programs[current]);
      showFailure(error);
      return;
    }
    cancelAnimationFrame(transition);
    if (views[current].globe && !views[index].globe) stage.reset();
    current = index;
    el("focus").disabled = !views[index].globe || !visible[selected];
    el("status").textContent = "";
    for (const [i, b] of Array.from(el("views").children).entries())
      b.setAttribute("aria-pressed", String(i === index));
    const from = frame;
    const begin = performance.now();
    const instant =
      !from || matchMedia("(prefers-reduced-motion: reduce)").matches;
    function morph(now) {
      const u = instant ? 1 : Math.min(1, Math.max(0, (now - begin) / 800));
      frame = blend(from, target, u * u * (3 - 2 * u));
      redraw();
      if (u < 1) transition = requestAnimationFrame(morph);
      else if (visible[selected] && views[index].globe) stage.focus(selected);
    }
    morph(begin);
  }
  function stop() {
    playing = false;
    cancelAnimationFrame(last);
    el("play").textContent = "Play";
  }
  function seek(t) {
    cancelAnimationFrame(transition);
    try {
      frame = animated[current] ? sample(current, t) : target;
    } catch (error) {
      stop();
      el("clock").value = position;
      showFailure(error);
      return;
    }
    el("status").textContent = "";
    el("clock").value = position = t;
    updateRecords(true);
    redraw();
  }
  el("play").onclick = () => {
    if (playing) return stop();
    playing = true;
    el("play").textContent = "Pause";
    const epoch = performance.now() - (position === 1 ? 0 : position * 16000);
    function tick(now) {
      seek(Math.max(0, Math.min(1, (now - epoch) / 16000)));
      if (playing && position < 1) last = requestAnimationFrame(tick);
      else stop();
    }
    last = requestAnimationFrame(tick);
  };
  Object.assign(el("clock"), { min: 0, max: 1, step: "any", value: 1 });
  el("clock").oninput = () => {
    stop();
    seek(Number(el("clock").value));
  };
  el("transport").hidden = !clock && !animated.some(Boolean);
  el("filter").hidden = !metric || lo === hi;
  el("metric").textContent = metric;
  Object.assign(el("cutoff"), { min: lo, max: hi, step: "any", value: lo });
  el("cutoff").oninput = el("search").oninput = () => {
    updateRecords();
    redraw();
  };
  el("reset").onclick = () => stage.reset();
  el("focus").onclick = () => stage.focus(selected);
  el("save").onclick = () => {
    const a = element("a", "");
    a.download = "holorune.png";
    a.href = stage.png();
    a.click();
  };
  function download(filename, source) {
    const a = element("a", "");
    a.download = filename;
    a.href = URL.createObjectURL(
      new Blob([source], { type: "application/json" }),
    );
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }
  el("program").onclick = () =>
    download(`view-${current + 1}.holo`, programs[current]);
  el("recipe").onclick = () =>
    download("composition.json", JSON.stringify(spec, null, 2));
  views.forEach((view, i) => {
    const b = element("button", view.name);
    b.onclick = () => change(i);
    el("views").append(b);
  });
  updateRecords();
  change(0);
}
