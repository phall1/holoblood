// The project's first name turning into its second: carved strokes crack, melt and pull together again.
// Run in a fresh session; it loops after 12 seconds.
const W = 0.3, H = 0.5, THICK = 0.08, DEPTH = 0.1, STEP = 0.94;
const ice = "#7fe9ff", bone = "#f3ece6", blood = "#d3122a", dark = "#7d0716";
const LOOP = 12;

// Every chunk of every letter, the same way each time this runs.
let seed = 7;
const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const mix = (a, b, t) => a + (b - a) * t;

const arc = (cx, cy, rx, ry, from, to, n) => Array.from({length: n + 1}, (_, i) => {
  const a = mix(from, to, i / n) * Math.PI / 180;
  return [cx + rx * Math.cos(a), cy + ry * Math.sin(a)];
});
const LETTERS = {
  H: [[[-W, -H], [-W, H]], [[W, -H], [W, H]], [[-W, 0], [W, 0]]],
  O: [arc(0, 0, W, H, 90, 450, 20)],
  L: [[[-W, H], [-W, -H], [W, -H]]],
  B: [[[-W, -H], [-W, H]], [[-W, H], [0, H], ...arc(0, H / 2, W * 0.9, H / 2, 80, -80, 8), [0, 0], [-W, 0]],
    [[0, 0], ...arc(0, -H / 2, W, H / 2, 80, -80, 8), [0, -H], [-W, -H]]],
  D: [[[-W, -H], [-W, H]], [[-W, H], [-0.05, H], ...arc(-0.05, 0, W + 0.05, H, 80, -80, 12), [-0.05, -H], [-W, -H]]],
  // The old name keeps to straight cuts, as runes do.
  R: [[[-W, -H], [-W, H]], [[-W, H], [W, H * 0.45], [-W, -0.02]], [[-W * 0.3, 0.12], [W, -H]]],
  U: [[[-W, -H], [-W, H], [W, H * 0.4], [W, -H]]],
  N: [[[-W, -H], [-W, H]], [[W, -H], [W, H]], [[-W, H * 0.45], [W, -H * 0.45]]],
  E: [[[-W, -H], [-W, H]], [[-W, H], [W, H * 0.62]], [[-W, 0.12], [W * 0.8, -0.1]], [[-W, -H * 0.62], [W, -H]]],
};

const length = line => line.slice(1).reduce((sum, p, i) => sum + Math.hypot(p[0] - line[i][0], p[1] - line[i][1]), 0);
function along(line, d) {
  for (let i = 1; i < line.length; i++) {
    const [a, b] = [line[i - 1], line[i]], part = Math.hypot(b[0] - a[0], b[1] - a[1]);
    if (d <= part || i === line.length - 1) { const t = part ? Math.min(d / part, 1) : 0; return {p: [mix(a[0], b[0], t), mix(a[1], b[1], t)], u: [(b[0] - a[0]) / part, (b[1] - a[1]) / part]}; }
    d -= part;
  }
}
// Strokes end at sharp corners, where two square ends meet; bends stay in one piece.
function strokes(line) {
  const out = [[line[0]]];
  for (let i = 1; i < line.length; i++) {
    out[out.length - 1].push(line[i]);
    if (i === line.length - 1) break;
    const [a, b, c] = [line[i - 1], line[i], line[i + 1]], turn = Math.atan2(c[1] - b[1], c[0] - b[0]) - Math.atan2(b[1] - a[1], b[0] - a[0]);
    if (Math.cos(turn) < 0.75) out.push([b]);
  }
  return out;
}
// Cuts the word into `count` chunks of about the same length. Each is a centre and three rings of
// four corners along the stroke, so a box can turn into a drop.
function chunks(word, x0, count) {
  const lines = [...word].flatMap((c, i) => LETTERS[c].flatMap(strokes).map(line => line.map(([x, y]) => [x + x0 + i * STEP, y])));
  const lengths = lines.map(length), total = lengths.reduce((a, b) => a + b, 0), sum = list => list.reduce((a, b) => a + b, 0);
  const shares = lengths.map(l => Math.max(1, Math.floor(count * l / total)));
  for (let i = 0; sum(shares) < count; i = (i + 1) % lines.length) shares[i]++;
  while (sum(shares) > count) shares[shares.indexOf(Math.max(...shares))]--;
  return lines.flatMap((line, k) => {
    const all = lengths[k], step = all / shares[k], [head, tail] = [line[0], line[line.length - 1]];
    const loop = Math.hypot(head[0] - tail[0], head[1] - tail[1]) < 1e-6;
    // The direction of a bend is measured across the cut, so neighbours share their corners.
    const cut = d => {
      const p = along(line, d).p, at = x => along(line, loop ? (x + all) % all : Math.min(Math.max(x, 0), all)).p, [a, b] = [at(d - 0.03), at(d + 0.03)];
      const l = Math.hypot(b[0] - a[0], b[1] - a[1]), u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
      // Slanted cuts stop inside the stroke they meet.
      const reach = Math.abs(u[0] * u[1]) > 0.1 ? 0.2 * THICK : THICK, over = loop ? 0 : d < 1e-6 ? -reach : d > all - 1e-6 ? reach : 0;
      return {p: [p[0] + u[0] * over, p[1] + u[1] * over], u};
    };
    return Array.from({length: shares[k]}, (_, i) => {
      const mid = cut((i + 0.5) * step), ring = ({p, u}) => [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([s, z]) => [p[0] - u[1] * s * THICK - mid.p[0], p[1] + u[0] * s * THICK - mid.p[1], z * DEPTH]);
      return {at: [mid.p[0], mid.p[1], 0], rings: [cut(i * step), mid, cut((i + 1) * step)].map(ring)};
    });
  });
}
const tidy = p => p.map(x => Math.round(x * 1000) / 1000);
function solid(rings, scale = 1) {
  const q = rings.map(r => r.map(p => tidy(p.map(x => x * scale)))), out = [];
  for (const k of [0, 1]) for (let i = 0; i < 4; i++) {
    const n = (i + 1) % 4;
    out.push(q[k][i], q[k][n], q[k + 1][n], q[k][i], q[k + 1][n], q[k + 1][i]);
  }
  return [...out, q[0][0], q[0][2], q[0][1], q[0][0], q[0][3], q[0][2], q[2][0], q[2][1], q[2][2], q[2][0], q[2][2], q[2][3]];
}
// A drop: a point above, widest below the middle.
const blob = (r, tall) => [[0.04, 1], [1, -0.25], [0.35, -0.8]].map(([w, y]) => [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([x, z]) => [(x + z) * 0.6 * r * w, y * r * tall, (z - x) * 0.6 * r * w]));

function chunk(id, points, keys) {
  for (const k of keys) k.position = tidy(k.position);
  world.put(id, {kind: "mesh", status: "simulated", source: "becoming", color: keys[0].color, position: keys[0].position, data: {points, keyframes: keys}});
}

// HOLO stays, and slides over to make room.
const before = -3.5 * STEP, after = -4 * STEP;
chunks("HOLO", 0, 78).forEach((c, i) => {
  const at = x => [c.at[0] + x, c.at[1], 0], points = solid(c.rings), wave = 4.6 + c.at[0] * 0.25;
  chunk(`holo${i}`, points, [
    {time: 0, position: at(before), color: bone},
    {time: 3, position: at(before), color: bone, ease: "smooth"},
    {time: wave, position: at((before + after) / 2), color: "#ff8d8d", ease: "smooth"},
    {time: 6.2, position: at(after), color: bone},
    {time: 10.6, position: at(after), color: bone, ease: "smooth"},
    {time: LOOP, position: at(before), color: bone},
  ]);
});

// RUNE cracks, melts into drops, and the drops climb into BLOOD.
const COUNT = 118, first = chunks("RUNE", before + 4 * STEP, COUNT), second = chunks("BLOOD", after + 4 * STEP, COUNT);
const byX = list => list.map((c, i) => [c.at[0] + 0.03 * c.at[1], i]).sort((a, b) => a[0] - b[0]).map(([, i]) => list[i]);
const from = byX(first), to = byX(second);
from.forEach((a, i) => {
  const b = to[i], late = random() * 0.7, push = [(random() - 0.5) * 0.14, (random() - 0.5) * 0.14, random() * 0.35];
  const pool = [mix(a.at[0], b.at[0], 0.5) + (random() - 0.5) * 0.7, -1.25 - random() * 0.35, (random() - 0.5) * 0.9];
  const start = solid(a.rings), end = solid(b.rings), drop = solid(blob(0.07 + random() * 0.05, 1.5)), rest = solid(blob(0.09 + random() * 0.05, 0.45));
  chunk(`word${i}`, start, [
    {time: 0, position: a.at, points: start, color: ice},
    {time: 2.2, position: a.at, points: start, color: ice, ease: "smooth"},
    {time: 2.6 + late * 0.4, position: a.at.map((x, k) => x + push[k]), points: solid(a.rings, 0.84), color: "#ffd9d2", ease: "smooth"},
    {time: 3.7 + late, position: pool, points: drop, color: blood, ease: "smooth"},
    {time: 4.2 + late, position: [pool[0], pool[1] - 0.05, pool[2]], points: rest, color: dark, ease: "smooth"},
    {time: 5.6 + late, position: b.at, points: end, color: blood},
    {time: 10, position: b.at, points: end, color: blood, ease: "smooth"},
    {time: 10.9 + late * 0.3, position: [pool[0], -1.5, pool[2]], points: rest, color: dark, ease: "smooth"},
    {time: LOOP, position: a.at, points: start, color: ice},
  ]);
});

// Drips run from the letters while the new name holds.
[[0, 0.2], [0.88, 1.5], [1.88, 0.7], [2.82, 2.1], [3.7, 1.1], [1.2, 2.6]].forEach(([x, wait], i) => {
  const top = [after + 4 * STEP + x, -H - THICK * 0.4, 0.02], none = solid(blob(0.004, 1)), t = 6.4 + wait * 0.8;
  const bead = solid(blob(0.06, 1.3)), long = solid(blob(0.06, 2.8));
  chunk(`drip${i}`, none, [
    {time: 0, position: top, points: none, color: blood},
    {time: t, position: top, points: none, color: blood, ease: "smooth"},
    {time: t + 0.5, position: [top[0], top[1] - 0.03, 0.02], points: bead, color: blood, ease: "smooth"},
    {time: t + 0.85, position: [top[0], top[1] - 0.16, 0.02], points: long, color: blood, ease: "smooth"},
    {time: t + 1.3, position: [top[0], -1.6, 0.02], points: bead, color: blood, ease: "smooth"},
    {time: t + 1.4, position: [top[0], -1.6, 0.02], points: none, color: dark},
    {time: LOOP, position: top, points: none, color: blood},
  ]);
});

world.put("camera", {kind: "panel", hidden: true, data: {camera_keyframes: [
  {time: 0, yaw: -0.3, pitch: 0.08, distance: 6.4, target: [0, -0.1, 0], ease: "smooth"},
  {time: 4, yaw: 0.02, pitch: 0, distance: 5.7, target: [0, -0.45, 0], ease: "smooth"},
  {time: 7, yaw: 0.2, pitch: 0.07, distance: 6.6, target: [0, -0.2, 0], ease: "smooth"},
  {time: LOOP, yaw: -0.3, pitch: 0.08, distance: 6.4, target: [0, -0.1, 0]},
]}});
world.style({background: "#08060a", bloom: 0.35});
world.view("field");
world.timeline({time: 0, speed: 1});
return {duration: LOOP, chunks: 78 + COUNT};
