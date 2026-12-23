// Runs the same calls through two builds of the engine and compares every reply and every bit.
// usage: node compare.mjs [OURS] [RUST]   (folders with holorune.js and holorune_bg.wasm)
import { readFileSync, readdirSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const root = resolve(import.meta.dirname, "../..");
const folders = [process.argv[2] ?? `${root}/build/web`, process.argv[3] ?? `${root}/site`].map((f) => resolve(f));
const engines = [];
for (const folder of folders) {
  const module = await import(pathToFileURL(`${folder}/holorune.js`));
  module.initSync({ module: readFileSync(`${folder}/holorune_bg.wasm`) });
  engines.push(module);
}
// The Rust web build sorts the keys of these two; what they say is compared, not their order.
const SORTED = ["inspect", "checkpoint"];
const sorted = (_, v) => (v && typeof v === "object" && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => (a < b ? -1 : 1))) : v);
const settle = (name, reply) => (SORTED.includes(name) && typeof reply === "string" ? JSON.stringify(JSON.parse(reply), sorted) : reply);

let calls = 0, values = 0, differ = 0;

function attempt(runtime, [name, ...args]) {
  try {
    return runtime[name](...args);
  } catch (error) {
    return { refused: String(error) };
  }
}

const bits = (xs) => new BigUint64Array(xs.buffer, xs.byteOffset, xs.length);
function same(a, b, note) {
  calls++;
  if (a instanceof Float64Array && b instanceof Float64Array && a.length === b.length) {
    values += a.length;
    const [x, y] = [bits(a), bits(b)];
    const wrong = x.reduce((n, v, i) => n + (v !== y[i]), 0);
    if (!wrong) return;
    const i = x.findIndex((v, k) => v !== y[k]);
    console.log(`DIFFERS ${note}: ${wrong} of ${a.length} values, first ${a[i]} and ${b[i]} at ${i}`);
  } else {
    if (JSON.stringify(a) === JSON.stringify(b)) return;
    console.log(`DIFFERS ${note}\n  ours ${JSON.stringify(a)?.slice(0, 300)}\n  rust ${JSON.stringify(b)?.slice(0, 300)}`);
  }
  differ++;
}

function session(note, steps) {
  const [ours, rust] = engines.map((e) => new e.Runtime());
  for (const step of steps) {
    same(settle(step[0], attempt(ours, step)), settle(step[0], attempt(rust, step)), `${note}: ${step[0]}(${String(step[1] ?? "").slice(0, 80)})`);
  }
  ours.free();
  rust.free();
}

const program = (nodes, size, outputs) => JSON.stringify({ version: 1, size, nodes, outputs });
for (const file of readdirSync(`${root}/demo`).filter((f) => f.endsWith(".holo"))) {
  const source = readFileSync(`${root}/demo/${file}`, "utf8");
  const spec = JSON.parse(source);
  const names = Object.keys(spec.outputs);
  const inputs = JSON.stringify(Object.fromEntries(Object.values(spec.nodes).filter((n) => n.op === "input").map((n) => [n.name, 0.125])));
  const steps = [["program"], ["inspect"], ["load", source], ["program"], ["inspect"]];
  for (let t = 0; t < 12; t++) {
    steps.push(["sample", t * 0.37 - 1, inputs, t % 2 === 1], ...names.map((n) => ["take", n]), ["take", names[0]], ["inspect"]);
  }
  steps.push(["checkpoint"], ["load", source], ["take", names[0]], ["load", "{"], ["patch", "{}"], ["patch", '{"a":1,"a":2}']);
  steps.push(["sample", 0, "[1]", false], ["sample", NaN, inputs, false], ["take", "é"]);
  session(file, steps);
}

// Every operator over random operands of many sizes, for the last bits of the maths.
let seed = 12345;
const random = () => (seed = (Math.imul(seed, 1103515245) + 12345) >>> 0) / 2 ** 32;
const SIZE = 20000;
const spread = (scale, low = -1) => Array.from({ length: SIZE }, () => (low + random() * (1 - low)) * scale);
const decades = () => Array.from({ length: SIZE }, () => (random() < 0.5 ? -1 : 1) * 10 ** (random() * 300 - 150));
const near = (step) => Array.from({ length: SIZE }, (_, i) => (i - SIZE / 2) * step * (1 + (random() - 0.5) * 2 ** -50));
const unary = {
  sin: [spread(1), spread(10), spread(1e6), spread(1e15), decades(), near(Math.PI / 4)],
  cos: [spread(1), spread(10), spread(1e6), spread(1e15), decades(), near(Math.PI / 4)],
  exp: [spread(1), spread(40), spread(700), spread(1e-9), Array.from({ length: SIZE }, () => -random() * 800)],
  log: [spread(2, 0.0001), spread(1e6, 1e-9), decades().map(Math.abs), near(1e-5).map((x) => 1 + Math.abs(x)), spread(1e-308, 0.0001)],
  sqrt: [spread(1, 0), decades().map(Math.abs)],
  floor: [spread(100), decades()],
  fract: [spread(100), spread(1e14)],
  abs: [spread(1)],
  neg: [spread(1)],
};
for (const [op, sets] of Object.entries(unary)) {
  sets.forEach((xs, i) => {
    const source = program({ x: { op: "data", values: xs }, y: { op, args: ["x"] } }, SIZE, { y: "y" });
    session(`${op} set ${i}`, [["load", source], ["sample", 0, "{}", false], ["take", "y"]]);
  });
}
const binary = {
  pow: [[spread(10, 0.0001), spread(20)], [spread(2, 0.5), spread(900)], [near(1e-9).map((x) => 1 + x), spread(1e10)], [spread(9).map(Math.round), spread(9, 0).map(Math.round)], [decades().map(Math.abs), spread(1)], [spread(1e-300, 0.1), spread(1.05, 0.9)]],
  atan2: [[spread(1), spread(1)], [decades(), decades()], [spread(1), spread(1e-20)], [spread(3).map(Math.round), spread(3).map(Math.round)]],
  mod: [[spread(100), spread(3, 0.01)], [spread(1e20), spread(-7, 0.01)]],
  min: [[spread(2).map(Math.round), spread(2).map(Math.round)]],
  max: [[spread(2).map(Math.round), spread(2).map(Math.round)]],
  add: [[spread(1), spread(1e9)]], sub: [[spread(1), spread(1e9)]], mul: [[spread(1), spread(1e9)]], div: [[spread(1), spread(1e9)]], lt: [[spread(1), spread(1)]],
};
const literal = (xs) => `[${Array.from(xs, (x) => (Object.is(x, -0) ? "-0.0" : String(x))).join(",")}]`;
for (const [op, sets] of Object.entries(binary)) {
  sets.forEach(([xs, zs], i) => {
    const source = `{"version":1,"size":${SIZE},"nodes":{"x":{"op":"data","values":${literal(xs)}},"z":{"op":"data","values":${literal(zs)}},"y":{"op":"${op}","args":["x","z"]}},"outputs":{"y":"y"}}`;
    session(`${op} set ${i}`, [["load", source], ["sample", 0, "{}", false], ["take", "y"]]);
  });
}
// One at a time where an overflow would hide the rest.
const edges = [0, "-0.0", 1, -1, 0.5, 2, -2, 3, 1e-320, -1e-320, 1e308, -1e308, 1.7976931348623157e308, 2.2250738585072014e-308, 0.7853981633974483, 1.5707963267948966, 3.141592653589793, 709.78, 710, -745.1, -746, 9007199254740993, 1e22];
for (const op of ["sin", "cos", "exp", "log", "sqrt"]) for (const a of edges) {
  session(`${op} ${a}`, [["load", `{"version":1,"size":1,"nodes":{"a":{"op":"const","value":${a}},"y":{"op":"${op}","args":["a"]}},"outputs":{"y":"y"}}`], ["sample", 0, "{}", false], ["take", "y"]]);
}
for (const op of ["pow", "atan2", "mod", "min", "max"]) for (const a of edges) for (const b of edges) {
  session(`${op} ${a} ${b}`, [["load", `{"version":1,"size":1,"nodes":{"a":{"op":"const","value":${a}},"b":{"op":"const","value":${b}},"y":{"op":"${op}","args":["a","b"]}},"outputs":{"y":"y"}}`], ["sample", 0, "{}", false], ["take", "y"]]);
}

console.log(`${calls} calls, ${values} values compared, ${differ} differ`);

function time(engine, source, inputs, frames) {
  const runtime = new engine.Runtime();
  const names = Object.keys(JSON.parse(source).outputs);
  runtime.load(source);
  const spans = [];
  for (let i = 0; i < frames; i++) {
    const start = performance.now();
    runtime.sample(i / 60, inputs, false);
    for (const name of names) runtime.take(name);
    spans.push(performance.now() - start);
  }
  runtime.free();
  return spans.sort((a, b) => a - b)[frames >> 1];
}
for (const [name, inputs] of [["bloom", "{}"], ["orbit", "{}"], ["resonance", "{}"]]) {
  const source = readFileSync(`${root}/demo/${name}.holo`, "utf8");
  const [ours, rust] = engines.map((e) => time(e, source, inputs, 300));
  console.log(`${name}: ${ours.toFixed(3)} ms a frame, Rust ${rust.toFixed(3)} ms`);
}
process.exit(differ ? 1 : 0);
