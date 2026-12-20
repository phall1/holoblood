"use strict";

const find = selector => document.querySelector(selector);
const samples = 4096;
const forms = [
  { name: "Silk knot", folds: 5, depth: .62, pitch: .42, scale: .305 },
  { name: "Pendulum", folds: 5, depth: .82, pitch: -.34, scale: .31 },
  { name: "Nautilus", folds: 9, depth: .42, pitch: .63, scale: .31 }
];

// The two edges of the ribbon are evaluated by the same graph at different phases.
function program(index) {
  const nodes = {
    folds: { op: "const", value: find("#folds").valueAsNumber },
    amplitude: { op: "const", value: find("#depth").valueAsNumber },
    u: { op: "u" }, time: { op: "time" }
  };
  function node(op, ...args) {
    const id = `n${Object.keys(nodes).length}`;
    nodes[id] = typeof op === "number" ? { op: "const", value: op } : { op, args };
    return id;
  }
  const mul = (a,b) => node("mul",a,b);
  const add = (a,b) => node("add",a,b);
  const sin = a => node("sin",a);
  const cos = a => node("cos",a);
  const angle = mul("u",node(2 * Math.PI));
  const wave = mul(angle,"folds");
  const phase = mul("time",node(.36));
  const pulse = sin(phase);
  const width = add(node(.85),mul(node(.23),pulse));
  const turn = index === 2 ? null : mul(angle,node(index === 0 ? 3 : 2));
  const radius = index === 1 ? null : node(.93);
  function edge(offset) {
    const t = add(phase,offset);
    const v = add(wave,t);
    if (index === 1) {
      const beat = mul(angle,node(3));
      return [sin(add(beat,t)),mul("amplitude",cos(v)),sin(add(turn,offset))];
    }
    const r = add(radius,mul("amplitude",cos(v)));
    if (index === 2) {
      const a = add(angle,mul(node(.36),sin(v)));
      return [mul(r,cos(a)),mul(r,sin(a)),mul("amplitude",sin(add(v,angle)))];
    }
    const a = add(turn,mul(node(-.16),offset));
    const z = mul(add(node(.86),mul(node(.22),pulse)),sin(v));
    return [mul(r,cos(a)),mul(r,sin(a)),z];
  }
  const [x,y,z] = edge(mul(width,node(-.5)));
  const [x2,y2,z2] = edge(mul(width,node(.5)));
  return { version: 1, size: samples, nodes, outputs: { x,y,z,x2,y2,z2 } };
}

function webgl(gl) {
  const pipeline = gl.createProgram();
  function attach(type, source) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader,gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(shader));
    gl.attachShader(pipeline,shader);
    gl.deleteShader(shader);
  }
  attach(gl.VERTEX_SHADER, `#version 300 es
    layout(location=0) in vec3 a;
    layout(location=1) in vec3 b;
    uniform vec2 scale;
    uniform float intensity;
    out vec3 light;
    void main() {
      float lane = float(gl_InstanceID) / 63.;
      float u = float(gl_VertexID) / 4095.;
      vec3 p = mix(a,b,lane);
      float depth = smoothstep(-1.5,1.5,p.z);
      gl_Position = vec4(p.xy * scale,0.,1.-p.z*.115);
      float edge = pow(abs(2.*lane-1.),12.);
      float sheen = pow(.5+.5*cos(38.*u-3.*lane),4.);
      float warm = smoothstep(.33,.93,lane+.22*sin(12.56637*u));
      vec3 tint = mix(vec3(.88,.22,.28),vec3(1.,.69,.19),warm);
      tint += vec3(.24,.28,.16) * (edge+sheen);
      float strand = .64+.36*cos(87.*lane);
      light = tint * intensity * (.08+.48*depth*depth) * (strand+edge+.5*sheen);
    }`);
  attach(gl.FRAGMENT_SHADER, `#version 300 es
    precision mediump float;
    in vec3 light;
    out vec4 frag;
    void main() { frag = vec4(light,1.); }`);
  gl.linkProgram(pipeline);
  if (!gl.getProgramParameter(pipeline,gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(pipeline));
  gl.useProgram(pipeline);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  for (let i = 0; i < 2; i++) {
    gl.enableVertexAttribArray(i);
    gl.vertexAttribPointer(i,3,gl.FLOAT,false,24,i*12);
  }
  const scale = gl.getUniformLocation(pipeline,"scale");
  const intensity = gl.getUniformLocation(pipeline,"intensity");
  gl.enable(gl.BLEND);
  gl.blendFunc(gl.ONE, gl.ONE);
  return (points, radius) => {
    const {width,height} = gl.canvas;
    gl.viewport(0,0,width,height);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.uniform2f(scale,2*radius/width,2*radius/height);
    gl.uniform1f(intensity,Math.min(1.6, radius/195));
    gl.bufferData(gl.ARRAY_BUFFER,points,gl.STREAM_DRAW);
    gl.drawArraysInstanced(gl.LINE_STRIP,0,samples,64);
  };
}

function ink(ctx) {
  return (points, radius) => {
    const {width,height} = ctx.canvas;
    ctx.clearRect(0,0,width,height);
    ctx.setTransform(1,0,0,-1,width/2,height/2);
    ctx.globalCompositeOperation = "lighter";
    ctx.lineWidth = Math.max(.75,radius/170);
    for (let i = 0; i <= 32; i++) {
      const b = i/32, a = 1-b;
      ctx.strokeStyle = i < 21 ? "#ee5371" : "#ffc85b";
      ctx.globalAlpha = i % 16 ? .26 : .72;
      ctx.beginPath();
      for (let j = 0; j < points.length; j += 24) {
        const zoom = radius / (1-.115*(a*points[j+2]+b*points[j+5]));
        ctx.lineTo(zoom*(a*points[j]+b*points[j+3]), zoom*(a*points[j+1]+b*points[j+4]));
      }
      ctx.closePath();
      ctx.stroke();
    }
    ctx.resetTransform();
  };
}

function renderer(reduced) {
  let canvas = find("#sculpture");
  const bloom = find("#glow").getContext("2d");
  const compact = matchMedia("(max-width: 760px)").matches;
  let draw;
  if (!reduced && !compact) {
    try {
      const gl = canvas.getContext("webgl2",{ depth:false, antialias:true });
      if (gl) {
        draw = webgl(gl);
        canvas.addEventListener("webglcontextlost", event => event.preventDefault());
        canvas.addEventListener("webglcontextrestored", () => { draw = webgl(gl); });
      }
    } catch (error) {
      console.warn(error);
      const replacement = canvas.cloneNode();
      canvas.replaceWith(replacement);
      canvas = replacement;
    }
  }
  const gpu = !!draw;
  draw ??= ink(canvas.getContext("2d"));
  find("#renderer").textContent = `${gpu ? "WebGL2" : "Canvas 2D"} · 4,096 samples`;
  const points = new Float32Array(samples*6);
  function paint(frame, yaw, pitch, scale) {
    const cy = Math.cos(yaw), sy = Math.sin(yaw), cx = Math.cos(pitch), sx = Math.sin(pitch);
    function rotate(x,y,z,start) {
      for (let i = 0, j = start; i < samples; i++, j += 6) {
        const depth = z[i]*cy-x[i]*sy;
        points[j] = x[i]*cy+z[i]*sy;
        points[j+1] = y[i]*cx-depth*sx;
        points[j+2] = y[i]*sx+depth*cx;
      }
    }
    rotate(frame.x,frame.y,frame.z,0);
    rotate(frame.x2,frame.y2,frame.z2,3);
    // Bound the perspective projection even at maximum amplitude and arbitrary orbit.
    let extent = 0;
    for (let j = 0; j < points.length; j += 3) {
      const x = points[j], y = points[j+1], z = points[j+2];
      extent = Math.max(extent,x*x+y*y+z*z);
    }
    draw(points,Math.min(canvas.width,canvas.height)*Math.min(scale,.466/Math.sqrt(extent)));
    const { width,height } = bloom.canvas;
    bloom.clearRect(0,0,width,height);
    bloom.drawImage(canvas,0,0,width,height);
  }
  return { canvas, paint, gpu };
}

function orbit(canvas, move) {
  let drag;
  canvas.onpointerdown = event => {
    canvas.setPointerCapture(event.pointerId);
    drag = event;
  };
  canvas.onlostpointercapture = () => { drag = null; };
  canvas.onpointermove = event => {
    if (drag?.pointerId !== event.pointerId) return;
    move((event.clientX-drag.clientX)*.009,(event.clientY-drag.clientY)*.009);
    drag = event;
  };
  canvas.onkeydown = event => {
    const delta = { ArrowLeft:[-.15,0], ArrowRight:[.15,0], ArrowUp:[0,-.15], ArrowDown:[0,.15] }[event.key];
    if (!delta) return;
    event.preventDefault();
    move(...delta);
  };
}

function download(graph, name) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([graph], {type:"application/json"}));
  link.download = `${name.toLowerCase().replaceAll(" ","-")}.holo`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href),1000);
}

async function studio() {
  const {createRuntime} = await import("./runtime.js");
  const runtime = await createRuntime();
  const motion = matchMedia("(prefers-reduced-motion: reduce)");
  const { canvas, paint, gpu } = renderer(motion.matches);
  const pause = find("#pause");
  let index = 0, time = 0, yaw = 0, pitch = 0, previous = 0;
  let paused = motion.matches, visible = true, pending = false;
  function request() {
    if (pending || !visible) return;
    pending = true;
    requestAnimationFrame(tick);
  }
  function tick(now) {
    pending = false;
    if (!visible) return;
    const delta = now-previous;
    if (!paused) request();
    if (!paused && previous && delta < (gpu ? 16 : 32)) return;
    if (!paused && previous) time += Math.min(.06,delta/1000)*find("#speed").valueAsNumber;
    previous = now;
    paint(runtime.frame(time,{}),yaw+.17*Math.sin(.23*time),pitch,forms[index].scale);
  }
  function transport() {
    find("#status").textContent = `${paused ? "Paused" : "Live"} · Rust / Wasm`;
    pause.setAttribute("aria-label",paused ? "Play" : "Pause");
    pause.querySelector("path").setAttribute("d",paused ? "M6 3v18l15-9z" : "M6 4h4v16H6zM14 4h4v16h-4z");
    previous = 0;
    request();
  }
  function edit(id) {
    const graph = program(index);
    const {revision,changed,reused} = id ? runtime.patch({
      expect: {[id]: runtime.inspect().definitions[id]},
      nodes: {[id]: graph.nodes[id]}
    }) : runtime.load(graph);
    find("#receipt").textContent = `Rev ${revision} · ${changed} changed · ${reused} reused`;
    find("#program").textContent = JSON.stringify(runtime.exportProgram(),null,2);
    request();
  }
  function labels() {
    find("#count").textContent = find("#folds").value;
    find("#amount").textContent = find("#depth").valueAsNumber.toFixed(2);
    find("#rate").textContent = `${find("#speed").valueAsNumber.toFixed(1)}×`;
    for (const slider of document.querySelectorAll(".deck input")) {
      slider.style.setProperty("--value",`${100*(slider.value-slider.min)/(slider.max-slider.min)}%`);
    }
  }
  function select(delta) {
    index = (index+delta+forms.length)%forms.length;
    const form = forms[index];
    find("#index").textContent = `Form 0${index+1} / 0${forms.length}`;
    find("#name").textContent = form.name;
    find("#folds").value = form.folds;
    find("#depth").value = form.depth;
    pitch = form.pitch;
    yaw = time = previous = 0;
    labels();
    edit();
  }
  select(0);
  transport();
  canvas.addEventListener("webglcontextrestored", request);
  motion.addEventListener("change", event => {
    if (event.matches) { paused = true; transport(); }
  });
  pause.onclick = () => { paused = !paused; transport(); };
  find("#prev").onclick = () => select(-1);
  find("#forward").onclick = () => select(1);
  find("#reset").onclick = () => { find("#speed").value = 1; select(0); };
  find("#export").onclick = () => download(runtime.exportText(),forms[index].name);
  find(".deck").oninput = event => {
    labels();
    if (event.target.id !== "speed") edit(event.target.id === "depth" ? "amplitude" : "folds");
  };
  for (const el of document.querySelectorAll(".deck button, .deck input, #export")) el.disabled = false;
  orbit(canvas,(dx,dy) => { yaw += dx; pitch += dy; request(); });
  new ResizeObserver(([entry]) => {
    const {width,height} = entry.contentRect;
    const ratio = Math.min(devicePixelRatio,2,Math.sqrt(1800000/(width*height)));
    canvas.width = Math.round(width*ratio);
    canvas.height = Math.round(height*ratio);
    find("#glow").width = Math.round(width/2);
    find("#glow").height = Math.round(height/2);
    request();
  }).observe(canvas);
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    previous = 0;
    request();
  }).observe(canvas);
}
studio().catch(error => {
  console.error(error);
  find("#status").textContent = "Engine unavailable · reload to retry";
  find("#program").textContent = "Could not load the WebAssembly program.";
});

const stages = [
  find("#explain").textContent,
  "A Rust VM runs JavaScript syntax against a staged copy of the world. Reads return copies. Explicit calls such as world.patch record edits. Scripts have no file, network or process access.",
  "HoloRune validates the staged world and checks the saved revision before replacing the session atomically. An uncaught error, invalid edit or stale write leaves the saved world intact.",
  "The session holds the current and previous worlds. Entities have stable IDs, geometry, links and evidence fields. Named snapshots preserve checkpoints across further edits.",
  "The scene builder projects geometry for the viewport. GPU passes animate particles, sample Atlas density and composite light with bloom. A label overlay adds context.",
  "Rune presents the scene alongside inspection tools and a timeline. The operator can orbit, switch projections and scrub time locally while the viewer follows saved revisions."
];

function selectOne(selector, update) {
  const buttons = [...document.querySelectorAll(selector)];
  buttons.forEach((button, index) => {
    button.addEventListener("click", () => {
      buttons.forEach(item => item.setAttribute("aria-pressed", String(item === button)));
      update(button, index);
    });
  });
}

selectOne(".pipeline button", (button, index) => {
  find("#step").textContent = `0${index + 1} / 06`;
  find("#stage").textContent = button.textContent;
  find("#explain").textContent = stages[index];
});
find("#next").addEventListener("click", () => {
  const current = find('.pipeline [aria-pressed="true"]');
  (current.nextElementSibling || find(".pipeline button")).click();
});

const captions = {
  room: find("figcaption").textContent,
  atlas: "Atlas · Simulated geographic density on the globe",
  graph: "Graph · Simulated relay connections in a schematic layout",
  field: "Field · Simulated latency across time and offered load",
  helix: "Assembly · A particle cloud forming a helix"
};
selectOne(".choices button", button => {
  const name = button.dataset.image;
  const image = find("figure img");
  image.src = find("figure a").href = `/${name}.webp`;
  image.alt = find("figcaption").textContent = captions[name];
  find("#capture").dispatchEvent(new CustomEvent("scene", {detail:name}));
});

find("#copy").addEventListener("click", async event => {
  const button = event.currentTarget;
  const code = find("#agent pre code");
  try {
    await navigator.clipboard.writeText(code.textContent);
    button.textContent = "Copied";
  } catch {
    window.getSelection().selectAllChildren(code);
    button.textContent = "Selected";
  }
  setTimeout(() => { button.textContent = "Copy"; }, 2000);
});

async function loadAtlas() {
  const response = await fetch("/atlas.bin");
  if (!response.ok) throw Error("Atlas unavailable");
  const stream = response.body.pipeThrough(new DecompressionStream("deflate"));
  const raw = new DataView(await new Response(stream).arrayBuffer());
  if (raw.byteLength !== 2048 * 1024 * 4) throw Error("Unexpected grid size");
  const counts = new Uint32Array(2048 * 1024);
  for (let i = 0; i < counts.length; i++) counts[i] = raw.getUint32(i * 4, true);
  if (counts.reduce((a,b) => a+b, 0) !== 1_000_000_000) throw Error("Invalid count");
  levels.push(counts);
  find("#level").disabled = false;
  explore();
}

function coarsen(counts, width) {
  const parent = new Uint32Array(counts.length / 4);
  let index = 0;
  for (let row = 0; row < counts.length; row += 2 * width) {
    for (let i = row; i < row + width; i += 2) {
      parent[index++] = counts[i] + counts[i + 1] + counts[i + width] + counts[i + width + 1];
    }
  }
  return parent;
}

function draw(counts, width) {
  const canvas = find(".map canvas");
  canvas.width = width;
  canvas.height = width / 2;
  const ctx = canvas.getContext("2d");
  const pixels = ctx.createImageData(width, width / 2);
  const peak = Math.log1p(counts.reduce((a, b) => Math.max(a, b), 0));
  for (let i = 0; i < counts.length; i++) {
    const t = Math.log1p(counts[i]) / peak;
    pixels.data[4*i] = 32 + 223 * Math.min(1,1.55*t);
    pixels.data[4*i + 1] = 24 + 215 * t*t;
    pixels.data[4*i + 2] = 28 + 120 * t**4;
    pixels.data[4*i + 3] = 255;
  }
  ctx.putImageData(pixels, 0, 0);
}

const levels = [];
function explore() {
  const level = find("#level").valueAsNumber;
  while (levels.length <= level) {
    const previous = levels.length - 1;
    levels.push(coarsen(levels[previous], 2048 >> previous));
  }
  const counts = levels[level];
  const width = 2048 >> level;
  const format = value => value.toLocaleString("en-US");
  find("#number").textContent = `${level} / 10`;
  find("#grid").textContent = `${format(width)} × ${format(width / 2)}`;
  find("#cells").textContent = format(counts.length);
  find("#base").textContent = format(4 ** level);
  find("#total").textContent = format(counts.reduce((a, b) => a + b, 0));
  draw(counts, width);
  probe();
}
const map = find(".map canvas");
let focusX = (36.82 + 180) / 360;
let focusY = (90 + 1.29) / 180;
function probe() {
  if (!levels.length) return;
  const { width, height } = map;
  const x = Math.min(width - 1, Math.max(0, Math.floor(focusX * width)));
  const y = Math.min(height - 1, Math.max(0, Math.floor(focusY * height)));
  const count = levels[find("#level").valueAsNumber][x + y * width];
  const lon = (x + .5) * 360 / width - 180;
  const lat = 90 - (y + .5) * 180 / height;
  find("#probe").textContent = `Cell center ${lat.toFixed(2)}°, ${lon.toFixed(2)}° · ${count.toLocaleString("en-US")} points`;
  map.parentElement.style.setProperty("--x", `${100 * (x + .5) / width}%`);
  map.parentElement.style.setProperty("--y", `${100 * (y + .5) / height}%`);
}
map.addEventListener("click", e => {
  const box = map.getBoundingClientRect();
  focusX = (e.clientX - box.left) / box.width;
  focusY = (e.clientY - box.top) / box.height;
  probe();
});
map.addEventListener("keydown", e => {
  const delta = { ArrowUp:[0,-1], ArrowDown:[0,1], ArrowLeft:[-1,0], ArrowRight:[1,0] }[e.key];
  if (!delta || !levels.length) return;
  e.preventDefault();
  focusX = Math.max(0, Math.min(1 - 1e-8, focusX + delta[0] / map.width));
  focusY = Math.max(0, Math.min(1 - 1e-8, focusY + delta[1] / map.height));
  probe();
});
find("#level").addEventListener("input", explore);
loadAtlas().catch(() => { find("#probe").textContent = "Could not load the grid. Reload in a browser with DecompressionStream support."; });
