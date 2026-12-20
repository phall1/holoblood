"use strict";

const find = selector => document.querySelector(selector);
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
  graph: "Graph · Simulated relay connections in a schematic layout",
  field: "Field · Simulated latency across time and offered load",
  helix: "Assembly · A particle cloud forming a helix"
};
selectOne(".choices button", button => {
  const name = button.dataset.image;
  const image = find("figure img");
  image.src = find("figure a").href = `/${name}.webp`;
  image.alt = find("figcaption").textContent = captions[name];
});

find("#copy").addEventListener("click", async event => {
  const button = event.currentTarget;
  const code = find("pre code");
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
  const canvas = find("canvas");
  canvas.width = width;
  canvas.height = width / 2;
  const ctx = canvas.getContext("2d");
  const pixels = ctx.createImageData(width, width / 2);
  const peak = Math.log1p(counts.reduce((a, b) => Math.max(a, b), 0));
  for (let i = 0; i < counts.length; i++) {
    const t = Math.log1p(counts[i]) / peak;
    pixels.data[4*i] = 7 + 248 * t ** 4;
    pixels.data[4*i + 1] = 20 + 229 * t;
    pixels.data[4*i + 2] = 37 + 400 * t - 240 * t*t;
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
const map = find("canvas");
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
