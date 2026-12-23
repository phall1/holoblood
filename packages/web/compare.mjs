// Runs the same calls through two builds of the engine and compares every reply and every bit.
// usage: node compare.mjs [OURS] [RUST]   (folders with holorune.js and holorune_bg.wasm; tools/rust-reference makes the second)
import { readFileSync, readdirSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const root = resolve(import.meta.dirname, "../..");
const folders = [process.argv[2] ?? `${root}/site`, process.argv[3] ?? `${root}/build/rust`].map((f) => resolve(f));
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

// It also reads them in order, so of two faults in a file it may name the other. Ours must then say
// the same of the file with its keys sorted.
function inOrder(source) {
  try {
    return JSON.stringify(JSON.parse(source), sorted);
  } catch {
    return source;
  }
}

let calls = 0, values = 0, differ = 0, reordered = 0;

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
    const [name, source] = step;
    let [a, b] = [ours, rust].map((runtime) => settle(name, attempt(runtime, step)));
    if (name === "load" && a.refused && b.refused && a.refused !== b.refused) {
      reordered++;
      a = attempt(ours, [name, inOrder(source)]);
    }
    same(a, b, `${note}: ${name}(${String(source ?? "").slice(0, 200)})`);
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

// Malformed input, in the same words, and an engine that still works after it.
const good = `{"version":1,"size":2,"nodes":{"a":{"op":"u"},"i":{"op":"input","name":"p"},"s":{"op":"state","name":"q","value":0.5},"b":{"op":"add","args":["a","s"]}},"outputs":{"x":"b"},"next":{"q":"i"}}`;
const bad = ["", " ", "{", "[]", "null", "1", '"', '"\\ud800"', "{}x", "\ufeff{}", "\ud800", "\0", '{"a":\n1,}', '{"nodes":{}}', '{"nodes":{"a":1}}', '{"nodes":{"a":{}}}', "[".repeat(200), '{"a":'.repeat(200), "1e999", "-", "tru", '{"expect":{},"nodes":{}}', '{"expect":{},"nodes":{"a":null}}', '{"expect":{"a":null},"nodes":{"a":null}}', '{"expect":{"z":null},"nodes":{"z":null}}', '{"expect":{"z":null},"nodes":{"z":{"op":"sin","args":["z"]}}}', '{"p":"1"}', '{"p":1,"p":2}', '{"p":1e400}', `{"p":${"9".repeat(400)}}`];
session("malformed", [["load", good], ...bad.flatMap((s) => [["load", s], ["patch", s], ["sample", 0, s, false], ["take", s]]), ["sample", 1, '{"p":2}', true], ["take", "x"], ["inspect"]]);
session("sizes", ["0", "1048577", "4294967295", "4294967296", "18446744073709551616", "-1", "1.0"].map((n) => ["load", good.replace('"size":2', `"size":${n}`)]));
// A reply that starts with a byte order mark keeps it.
session("marked", [["load", '{"version":1,"size":1,"nodes":{"\ufeffa":{"op":"data","values":[]}},"outputs":{"x":"\ufeffa"}}'], ["load", '{"version":1,"size":1,"nodes":{"\ufeffa":{"op":"u"}},"outputs":{"\ufeffx":"\ufeffa"}}'], ["program"], ["sample", 0, "{}", false], ["take", "\ufeffx"], ["take", "x"]]);
for (let i = 0; i < 4000; i++) {
  const text = [...good];
  for (let k = 1 + Math.floor(random() * 3); k; k--) text.splice(Math.floor(random() * text.length), Math.floor(random() * 3), '{}[]",:01-.eEu\\\n\ufeffé'[Math.floor(random() * 22)]);
  session("damaged", [["load", text.join("")], ["program"], ["sample", 1, '{"p":1}', true], ["take", "x"]]);
}

// Wide objects may cost a few times what they cost Rust, whatever order their names come in.
const wide = (n, item) => `{${Array.from({ length: n }, (_, i) => `"${((i * 2654435761) % 4294967296).toString(36)}":${item}`).join()}}`;
const small = '{"version":1,"size":1,"nodes":{"a":{"op":"u"}},"outputs":{"o":"a"}}';
for (const [name, ...steps] of [
  ["outputs", ["load", `{"version":1,"size":1,"nodes":{"a":{"op":"u"}},"outputs":${wide(60000, '"a"')}}`]],
  ["nodes", ["load", `{"version":1,"size":1,"nodes":${wide(45000, '{"op":"u"}')},"outputs":{"o":"a"}}`]],
  ["edits", ["load", small], ["patch", `{"expect":${wide(80000, "null")},"nodes":${wide(80000, "null")}}`]],
  ["new nodes", ["load", small], ["patch", `{"expect":${wide(40000, "null")},"nodes":${wide(40000, '{"op":"u"}')}}`]],
  ["inputs", ["load", small], ["sample", 0, wide(60000, "1"), false]],
]) {
  const [ours, rust] = engines.map((e) => {
    const runtime = new e.Runtime(), start = performance.now();
    const replies = steps.map((s) => attempt(runtime, s));
    return { replies, ms: performance.now() - start };
  });
  same(ours.replies, rust.replies, `wide ${name}`);
  console.log(`wide ${name}: ${ours.ms.toFixed(0)} ms, Rust ${rust.ms.toFixed(0)} ms`);
  if (ours.ms > 10 * rust.ms + 100) { differ++; console.log(`DIFFERS wide ${name}: too slow`); }
}

// Many engines at once, each with its own program, then more in the places they leave.
for (let round = 0; round < 2; round++) {
  const open = engines.map((e) => Array.from({ length: 5000 }, () => new e.Runtime()));
  const source = (i) => program({ a: { op: "const", value: i } }, 1, { x: "a" });
  for (const at of [0, 1, 1022, 1023, 1024, 4999]) {
    const steps = [["load", source(at)], ["program"], ["sample", 0, "{}", false], ["take", "x"]];
    for (const step of steps) same(...open.map((list) => attempt(list[at], step)), `engine ${at} of 5000: ${step[0]}`);
  }
  same(...open.map((list) => attempt(list[1023], ["program"])), "engine 1023 again");
  for (const runtime of open.flat()) runtime.free();
}

console.log(`${calls} calls, ${values} values compared, ${differ} differ; ${reordered} files with two faults compared in key order`);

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
