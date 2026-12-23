// Holds this build to the Rust one: the same files, input and frames, compared byte for byte.
//   node packages/player/compare.mjs [OURS.wasm] [RUST.wasm] [WORLD.json ...]   (tools/rust-reference makes the second)
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../../', import.meta.url))
const [ours = `${root}player/web/player.wasm`, rust = `${root}build/rust/player.wasm`, ...more] = process.argv.slice(2)

const ROOM = 1024
const modules = new Map()
/** A player module as plain functions over bytes. */
function player(path) {
  if (!modules.has(path)) modules.set(path, new WebAssembly.Module(readFileSync(path)))
  const { exports: e } = new WebAssembly.Instance(modules.get(path), {})
  e.__wasm_call_ctors?.()
  const text = e.holo_alloc(ROOM, 16) >>> 0, info = e.holo_alloc(40, 16) >>> 0, frame = e.holo_alloc(24, 16) >>> 0
  const bytes = (at, n) => Buffer.from(new Uint8Array(e.memory.buffer, at, n))
  const words = () => { const b = bytes(text, ROOM); return b.subarray(0, b.indexOf(0)).toString() }
  const copy = (call, world, count, size) => {
    if (!count) return Buffer.alloc(0)
    const at = e.holo_alloc(count * size, 16) >>> 0
    call(world, at, count)
    const out = bytes(at, count * size)
    e.holo_free(at, count * size)
    return out
  }
  return {
    e,
    open(file) {
      const at = e.holo_alloc(Math.max(file.length, 1), 16) >>> 0
      new Uint8Array(e.memory.buffer).set(file, at)
      const began = performance.now()
      const world = e.holo_open(at, file.length, text, ROOM)
      const ms = performance.now() - began
      e.holo_free(at, Math.max(file.length, 1))
      return { world, ms, why: world ? '' : words() }
    },
    info(world) { e.holo_info(world, info, 1); return bytes(info, 36) },
    label(world, slot) { e.holo_label(world, slot, text, ROOM); return words() },
    draw(world, w, h) {
      e.holo_draw(world, w, h, frame, 1)
      const f = bytes(frame, 24)
      return { f, vertices: copy(e.holo_vertices, world, f.readUInt32LE(8), 32), labels: copy(e.holo_labels, world, f.readUInt32LE(16), 12) }
    },
  }
}

// The player never closes a world, so both start afresh now and then to give their memory back.
let [a, b] = [player(ours), player(rust)]
let files = 0, refused = 0, frames = 0, vertices = 0, tied = 0, different = 0
const fail = (what, x, y) => { if (++different <= 20) console.log(`DIFFERS ${what}\n  ours ${x}\n  rust ${y}`) }
const same = (what, x, y) => { if (Buffer.isBuffer(x) ? !x.equals(y) : x !== y) fail(what, Buffer.isBuffer(x) ? x.toString('hex').slice(0, 160) : x, Buffer.isBuffer(y) ? y.toString('hex').slice(0, 160) : y) }

/** See-through panes at exactly the same depth may come in either order: Rust's sort is unstable. */
function sorted(v, opaque) {
  const panes = []
  for (let at = opaque * 32; at < v.length;) {
    // A pane is a triangle or a quad: quads repeat their first corner as their fourth.
    const quad = at + 192 <= v.length && v.subarray(at, at + 32).equals(v.subarray(at + 96, at + 128))
    const pane = v.subarray(at, at += quad ? 192 : 96)
    let depth = 0
    for (let k = 12; k < pane.length; k += 32) depth = Math.fround(depth + pane.readFloatLE(k))
    panes.push([depth / (pane.length / 32), pane.toString('hex')])
  }
  return panes.sort(([d, x], [f, y]) => f - d || (x < y ? -1 : x > y ? 1 : 0)).map(([, x]) => x).join()
}

function picture(what, x, y) {
  frames++
  vertices += x.vertices.length / 32
  same(`${what}: frame`, x.f, y.f)
  same(`${what}: labels`, x.labels, y.labels)
  if (x.vertices.equals(y.vertices)) return
  const opaque = x.f.readUInt32LE(12)
  if (x.vertices.length === y.vertices.length && sorted(x.vertices, opaque) === sorted(y.vertices, opaque) && x.vertices.subarray(0, opaque * 32).equals(y.vertices.subarray(0, opaque * 32))) tied++
  else {
    let at = 0
    while (x.vertices[at] === y.vertices[at]) at++
    fail(`${what}: vertex ${at >> 5} of ${x.vertices.length >> 5}, ${opaque} opaque`, x.vertices.subarray(at & ~31, (at & ~31) + 32).toString('hex'), y.vertices.subarray(at & ~31, (at & ~31) + 32).toString('hex'))
  }
}

/** Opens one file in both and, when it plays, drives both the same way. */
function world(what, file, long = false) {
  if (++files % 1000 === 0) [a, b] = [player(ours), player(rust)]
  const [p, q] = [a.open(file), b.open(file)]
  same(`${what}: refusal`, p.why, q.why)
  if (!p.world || !q.world) { refused++; return }
  same(`${what}: info`, a.info(p.world), b.info(q.world))
  const info = a.info(p.world)
  for (let slot = 0; slot < info.readUInt32LE(28); slot++) same(`${what}: label ${slot}`, a.label(p.world, slot), b.label(q.world, slot))
  const from = info.readDoubleLE(0), to = info.readDoubleLE(8)
  const act = (name, ...args) => { a.e[name](p.world, ...args); b.e[name](q.world, ...args) }
  const look = (step) => picture(`${what} ${step}`, a.draw(p.world, 1000, 600), b.draw(q.world, 1000, 600))
  look('start')
  if (!long) { act('holo_seek', from + (to - from) * 0.37); look('part'); return }
  for (let i = 0; i <= 12; i++) { act('holo_seek', from + (to - from) * i / 12); look(`seek ${i}`) }
  act('holo_toggle'); look('toggle')
  for (const s of [0.016, 0.7, 1.3, 1e9]) { act('holo_advance', s); look(`advance ${s}`) }
  act('holo_seek', from + (to - from) * 0.6)
  for (const [dx, dy] of [[40, 12], [-300, 900], [1e4, -50], [7, -2000], [3e13, 1]]) { act('holo_orbit', dx, dy); look(`orbit ${dx}`) }
  for (const z of [0.3, -1.7, 40, -90, 2]) { act('holo_zoom', z); look(`zoom ${z}`) }
  act('holo_reset')
  for (const [w, h] of [[320, 900], [0, 0], [1, 1], [2560.5, 1440]]) picture(`${what} ${w}x${h}`, a.draw(p.world, w, h), b.draw(q.world, w, h))
}

let seed = 7
const roll = (n) => { seed = (Math.imul(seed ^ (seed >>> 15), 0x2c1b3c6d) + 0x9e3779b9) | 0; return ((seed ^ (seed >>> 13)) >>> 0) % n }
const T = [[0, 0, 0], [1, 0, 0], [0, 1, 0]]
const wrap = (entities, rest = {}) => JSON.stringify({ format: 'holorune.world/1', world: { entities, ...rest } })
const text = (what, s) => world(what, Buffer.from(s))

for (const path of ['player/web/bubble-sort.json', 'player/web/bridge.json']) world(path, readFileSync(root + path), true)
for (const path of more) world(path, readFileSync(path), true)

// Whole worlds made at random, every part of the format in play.
const some = (list) => list[roll(list.length)]
const maybe = (o, key, value) => { if (roll(3) === 0) o[key] = value() }
const real = (reach) => some([() => roll(9) - 4, () => (roll(2e9) - 1e9) / 1e9 * reach, () => (roll(2e6) - 1e6) / 1e6 * reach, () => Math.fround(roll(1e9) / 1e9) * reach, () => (roll(1000) - 500) * 1e-9])()
const xyz = (reach = 2) => [real(reach), real(reach), real(reach)]
const color = () => '#' + roll(1 << 24).toString(16).padStart(6, '0')
const rising = (n, make) => { let t = real(5); return Array.from({ length: n }, () => ({ time: t += 0.01 + Math.abs(real(2)), ...make() })) }
function entity(ids) {
  const kind = some(['mesh', 'mesh', 'mesh', 'path', 'path', 'node', 'panel']), n = 3 * (1 + roll(12))
  const points = () => Array.from({ length: n }, () => xyz())
  const data = { points: points() }, e = { kind, data }
  if (kind === 'node' || kind === 'panel') e.hidden = true
  maybe(data, 'opacity', () => some([0, 0.3, 1, 2, -1, '0.5', null]))
  maybe(data, 'wireframe', () => some([true, false, 1]))
  if (roll(20) === 0) data[some(['missing', 'graph_only'])] = true
  maybe(data, 'properties', () => ({ missing: roll(9) === 0, any: [1, { x: null }] }))
  if (roll(2)) data.keyframes = rising(1 + roll(6), () => {
    const k = { size: 1 }
    maybe(k, 'position', () => xyz()); maybe(k, 'color', color); maybe(k, 'ease', () => some(['linear', 'smooth', 'in', 'out', 'step']))
    if (kind !== 'node' && kind !== 'panel') maybe(k, 'points', points)
    return k
  })
  maybe(e, 'label', () => some(['A', 'long label', 'é 日本 🌍', '']))
  maybe(e, 'position', () => xyz(3)); maybe(e, 'color', color)
  maybe(e, 'links', () => [some(ids)]); maybe(e, 'confidence', () => some([0, 0.5, 1, null]))
  maybe(e, 'status', () => some(['', 'simulated', 'inferred'])); maybe(e, 'size', () => roll(9))
  return e
}
for (let i = 0; i < 1500; i++) {
  const ids = Array.from({ length: 1 + roll(9) }, (_, k) => `e${k}`), entities = Object.fromEntries(ids.map((id) => [id, entity(ids)]))
  if (roll(3) === 0) entities.shot = { kind: 'panel', hidden: true, data: { camera_keyframes: rising(1 + roll(4), () => { const k = { yaw: real(4) }; maybe(k, 'pitch', () => real(2)); maybe(k, 'distance', () => 0.5 + Math.abs(real(9))); maybe(k, 'target', () => xyz()); maybe(k, 'ease', () => some(['smooth', 'in', 'out', 'step'])); return k }) } }
  const rest = {}
  maybe(rest, 'camera', () => ({ yaw: some([real(7), real(1e6), real(1e38)]), pitch: real(3), distance: 0.01 + Math.abs(real(9)), target: xyz() }))
  maybe(rest, 'style', () => ({ paper: true, background: color(), ink: color(), bloom: some([0, 0.5]), motion: roll(2) === 0 }))
  maybe(rest, 'time', () => some([0, real(20), 1.7e9])); maybe(rest, 'speed', () => some([0, 1, -2, 0.25])); maybe(rest, 'selected', () => some([null, some(ids)]))
  world(`random ${i}`, Buffer.from(wrap(entities, rest)), true)
}

// Every number must be the nearest double. The world's time carries one through whole.
const digits = (n) => Array.from({ length: n }, () => roll(10)).join('')
for (let i = 0; i < 60000; i++) {
  const whole = some(['0', String(1 + roll(9)), 1 + roll(9) + digits(roll(12))]), part = roll(4) ? '.' + digits(1 + roll(some([4, 17, 22, 40, 900]))) : ''
  const power = roll(3) === 0 ? some(['e', 'E']) + some(['', '+', '-']) + roll(some([5, 30, 340])) : ''
  text('number', `{"format":"holorune.world/1","world":{"time":${some(['', '-'])}${whole}${part}${power},"revision":${whole}}}`)
}
for (const n of ['1e13', '9007199254740993', '9007199254740992.5', '0.500000000000000166533453693773481063544750213623046875', '2.2250738585072011e-308', '4.9e-324', '2.4703282292062327e-324', '2.4703282292062328e-324', '1e-400', '1e400', '0e999999999999', '-0', '-0.0', '1.', '.5', '01', '+1', '1e', '1e+', '--1', '1.5.5', '123456789012345678901234567890e-20', `0.${'0'.repeat(400)}1e401`]) text(`number ${n}`, `{"format":"holorune.world/1","world":{"time":${n}}}`)
// The exact middle between two doubles, 2^-1075 the least of them, and what lies just either side of it.
for (let i = 0; i < 3000; i++) {
  const halvings = i < 40 ? 1075 : 1 + roll(1075), odd = i < 40 ? BigInt(2 * i + 1) : (1n << 53n) + 2n * (BigInt(roll(2 ** 21)) << 32n | BigInt(roll(2 ** 31))) + 1n
  const middle = String(odd * 5n ** BigInt(halvings))
  for (const n of [middle, `${middle}.${'0'.repeat(roll(900))}1`, `${middle.slice(0, -1)}4.${'9'.repeat(1 + roll(900))}`, `${middle}000`]) text(`middle ${odd} / 2^${halvings}`, `{"format":"holorune.world/1","world":{"time":${n}e-${halvings}}}`)
}
for (let e = -360; e < 330; e++) for (const n of ['1', '9999999999999999999', '18014398509481985', '12345678901234567890123']) text(`number ${n}e${e}`, `{"format":"holorune.world/1","world":{"time":${n}e${e}}}`)
for (const n of ['18446744073709551615', '18446744073709551616', '99999999999999999999', '-0', '0', '1.0', '1e2', '-1']) text(`revision ${n}`, `{"format":"holorune.world/1","world":{"revision":${n}}}`)

// Files to refuse, and files that only look as if they should be.
const mesh = (rest = '', data = '') => `{"kind":"mesh"${rest},"data":{"points":${JSON.stringify(T)}${data}}}`
const one = (e) => `{"format":"holorune.world/1","world":{"entities":{"a":${e}}}}`
const track = (keys) => one(mesh('', `,"keyframes":${keys}`))
const lists = [
  ['', '{', '[]', 'null', '{"format":', '{"format":"holorune.world/2","world":{}}', '{"world":{}}', '{"format":"holorune.world/1"}', '{"format":"holorune.world/1","world":{}} x', '{"format":"holorune.world/1","world":{},}', '{"format":"holorune.world/1",,"world":{}}', '{"format":"a","format":"b"}'],
  ['{"tempo":1}', '{"view":"graph"}', '{"view":"field"}', '{"view":"x\\"\\u00e9"}', '{"camera":{"distance":0}}', '{"camera":{"yaw":1e39}}', '{"camera":{"yaw":1,"yaw":2}}', '{"camera":{"yaw":1 "pitch":2}}', '{"camera":{"roll":1}}', '{"camera":[]}', '{"camera":{"target":[1,2]}}', '{"camera":{"target":[1,2,3e7]}}', '{"style":{"bloom":2}}', '{"style":{"marker_scale":5}}', '{"style":{"ink":"red"}}', '{"style":{"paper":1}}', '{"density":null}', '{"density":{"a":[1,{"b":"c"}]}}', '{"density":nul}', '{"time":1e14}', '{"speed":1e7}', '{"selected":"zz"}', '{"selected":null}', '{"selected":3}', '{"entities":[]}', '{"\\u0074ime":4}', '{"ti\\u00e9me":4}', '{"\\ud83c\\udf0d":4}', '{"":4}', '{"view":"\\ud800"}', '{"view":"\\udc00"}', '{"view":"\\ud800\\u0041"}', '{"view":"\\x"}', '{"view":"\\u12"}', '{"view":"a\nb"}', '{"view":"abc', '{time:1}', '{"time" 1}', '{"revision":-1}'].map((w) => `{"format":"holorune.world/1","world":${w}}`),
  ['{"kind":"globe"}', '{"kind":"blob"}', '{"kind":"mesh"}', '{}', '{"kind":"mesh","data":[]}', '{"kind":"mesh","data":{"points":[]}}', '{"kind":"mesh","data":{"points":[[0,0,0]]}}', '{"kind":"mesh","data":{"points":[[0,0]]}}', '{"kind":"mesh","data":{"points":12}}', '{"kind":"mesh","data":{"points":[[0,0,1e8]]}}', '{"kind":"mesh","data":{"points":[[0,0,0],[1}}', '{"kind":"node","hidden":true,"data":{"points":12}}', '{"kind":"node","hidden":true,"data":[1,2]}', '{"kind":"node","hidden":true,"data":{"camera_keyframes":[{"time":0,"yaw":1}]}}', '{"kind":"node","data":{"graph_only":true}}', '{"kind":"node","data":{"properties":{"missing":true}}}', '{"kind":"node","data":{"properties":{"missing":true,"missing":false}}}', '{"kind":"node","data":{"points":[1],"points":[2]}}', mesh(',"color":"red"'), mesh(',"color":""'), mesh(',"size":-1'), mesh(',"size":1e6'), mesh(',"status":"guess"'), mesh(',"status":"observed"'), mesh(',"status":"observed","source":" \\u00a0\\u2003\\n"'), mesh(',"status":"observed","source":"\\u200b"'), mesh(',"links":["zz"]'), mesh(',"links":["a"]'), mesh(',"confidence":7'), mesh(',"confidence":null'), mesh(',"observed_at":"x"'), mesh(`,"label":"${'é'.repeat(128)}"`), mesh(`,"label":"${'é'.repeat(129)}"`), mesh(`,"source":"${'x'.repeat(2049)}"`), mesh('', ',"wireframe":null,"opacity":"0.5","missing":"n/a","properties":7'), mesh('', ',"keyframes":null'), mesh('', ',"properties":{"missing":[1,{"a":tru}]}'), mesh('', `,"deep":${'['.repeat(64)}${']'.repeat(64)}`), mesh('', `,"deep":${'['.repeat(63)}${']'.repeat(63)}`), mesh('', `,"opacity":${'['.repeat(65)}${']'.repeat(65)}`)].map(one),
  ['[]', '{}', '[{"time":1}]', '[{"size":1}]', '[{"time":0,"size":2},{"time":0,"size":3}]', '[{"time":0,"size":-1}]', '[{"time":0,"color":"#+12345"}]', '[{"time":0,"position":[1,2]}]', '[{"time":0,"siz":2}]', '[{"time":0,"ease":"bogus","size":1}]', '[{"time":0,"points":[[0,1,2]]}]', '[{"time":0,"size":2}]', '[{"time":0,"size":1,"position":null}]', '[{"time":2e13,"size":1}]', '[{"time":0,"size":1},{"time":1},{"time":0,"size":1}]', '[{"time":0,"size":1},]', '[{"time":0,"size":1}{}]'].map(track),
  ['a b', '', 'x'.repeat(96), 'x'.repeat(97), 'é', 'a\\u0062', 'A.z_9:-'].map((id) => one(mesh()).replace('"a"', `"${id}"`)),
  [`{"format":"holorune.world/1","world":{"entities":{"a":${mesh(',"label":"first"')},"b":${mesh(',"label":"b"')},"a":${mesh(',"label":"last"')},"c":${mesh()},"b":${mesh(',"label":"b2"')},"a":${mesh(',"label":"very last"')}}}}`],
  ['a', 'b'].map((id) => `{"format":"holorune.world/1","world":{"entities":{"${id}":{"kind":"panel","hidden":true,"data":{"camera_keyframes":[{"time":0,"yaw":2}]}},"a":{"kind":"panel","hidden":true,"data":{"camera_keyframes":[{"time":0,"distance":0}]}}}}}`),
]
for (const list of lists) for (const s of list) text(s.slice(0, 200), s)
world('not UTF-8', Buffer.concat([Buffer.from('{"format":"'), Buffer.from([0xff, 0x22])]))
world('not UTF-8 inside', Buffer.from(one(mesh(',"label":"@"'))).map((c) => (c === 0x40 ? 0xc3 : c)))
world('cut label', Buffer.from(one(mesh(`,"source":"${'é'.repeat(700)}","label":"é"`).replace('"source"', '"é"'))))
text('long reason', `{"format":"${'é'.repeat(700)}","world":{}}`)
text('long reason, odd', `{"format":"x${'é'.repeat(700)}","world":{}}`)

// Damage: a good file with a few bytes changed must be refused in the same words, or play the same.
const good = [track('[{"time":0,"position":[0,1,2]},{"time":1.5,"color":"#a0b0c0","ease":"in"}]'), one(mesh(',"label":"x\\u00e9","links":["a"],"position":[1,2,3e-3]', ',"free":{"a":[true,false,null,"\\n"]},"properties":{"missing":false},"wireframe":true')), readFileSync(`${root}player/web/bubble-sort.json`, 'utf8').slice(0, 2500)]
for (let i = 0; i < 60000; i++) {
  let src = Buffer.from(some(good))
  for (let k = 1 + roll(4); k; k--) src[roll(src.length)] = roll(2) ? roll(256) : '[]{},:"0-9e.\\u'.charCodeAt(roll(14))
  if (roll(4) === 0) src = src.subarray(0, roll(src.length + 1))
  world('damaged', src)
}

// Lines that cross the eye plane from far away, whose ends land anywhere up to infinity.
const away = () => roll(2e9) / 100 - 1e7
for (let i = 0; i < 8000; i++) {
  const z = away(), points = [[away(), away(), z], [away(), away(), roll(2) ? -z : away()], [away(), away(), away()]]
  world(`far line ${i}`, Buffer.from(wrap({ a: roll(2) ? { kind: 'path', data: { points } } : { kind: 'mesh', data: { points, wireframe: true } } }, { camera: { yaw: 0, pitch: 0, distance: 1 + roll(3) } })))
}

// The limits.
const many = (n) => `[${'[0,0,0],'.repeat(n - 1)}[0,0,0]]`
const path = (points, rest = '') => one(`{"kind":"path","data":{"points":${points}${rest}}}`)
text('500000 points', path(many(500000)))
text('500001 points', path(many(500001)))
text('300000 twice', path(many(300000), `,"keyframes":[{"time":0,"points":${many(300000)}}]`))
text('too much motion', path(many(499999), `,"keyframes":[{"time":-1,"size":1},{"time":0,"points":${many(499999)}}]`))
const crowd = (n) => wrap(Object.fromEntries(Array.from({ length: n }, (_, i) => [`n${i}`, { kind: 'node', hidden: true }])))
text('100000 entities', crowd(100000))
text('100001 entities', crowd(100001))

// What a file may cost: a few times what it costs Rust. Both open it in fresh memory, the faster of two counts.
function cost(what, src) {
  const file = Buffer.from(src)
  const [x, y] = [ours, rust].map((path) => {
    const runs = [0, 1].map(() => {
      const p = player(path)
      try { const { ms, why } = p.open(file); return { ms, why, mb: p.e.memory.buffer.byteLength / 2 ** 20 } } catch (e) { return { ms: Infinity, why: String(e), mb: Infinity } }
    })
    return { ...runs[0], ms: Math.min(...runs.map((r) => r.ms)) }
  })
  files++
  const line = `${what} (${(file.length / 1e6).toFixed(1)} MB): ${x.ms.toFixed(0)} ms and ${x.mb.toFixed(0)} MB, Rust ${y.ms.toFixed(0)} ms and ${y.mb.toFixed(0)} MB`
  console.log(line)
  same(`${what}: refusal`, x.why, y.why)
  if (x.ms > 10 * y.ms + 100 || x.mb > 2 * y.mb + 8) fail(line, 'too much', '')
}
const listed = (n, make) => `{"format":"holorune.world/1","world":{"entities":{${Array.from({ length: n }, (_, i) => make(i)).join()}}}}`
const node = '{"kind":"node","hidden":true}'
cost('one id a million times', listed(1e6, () => `"a":${node}`))
cost('a thousand ids in turn', listed(3e5, (i) => `"n${i % 1000}":${mesh()}`))
cost('99999 nodes', listed(99999, (i) => `"n${i}":${node}`))
cost('99999 meshes', listed(99999, (i) => `"n${i}":${mesh()}`))
cost('300000 ids', listed(3e5, (i) => `"n${i}":${node}`))
cost('ids that share a long start', listed(60000, (i) => `"${'x'.repeat(88)}${String(i).padStart(8, '0')}":${node}`))
cost('ids each one longer, and links to the least', listed(3000, (i) => `"${'x'.repeat(i + 1)}":{"kind":"node","hidden":true,"links":[${'"x",'.repeat(150)}"x"]}`))
const half = String(((1n << 53n) + 1n) * 5n ** 1074n)
for (const [what, n, count] of [['ordinary', '1.2345678901234567', 30000], ['least scale', '1e-1290', 30000], ['tiny', '1e-300', 30000], ['small', '1.2345678901234567e-38', 30000], ['subnormal', '4.9e-324', 30000], ['800 digits', `0.${'1234567890'.repeat(80)}`, 1000], ['800 tiny digits', `0.${'1234567890'.repeat(80)}e-900`, 1000], ['middles of 17 digits', '9007199254740993', 30000], ['middles of 767 digits', `${half}e-1074`, 1000], ['past the middle by 2000 digits', `${half}.${'0'.repeat(2000)}1e-1074`, 300]]) cost(`${what} numbers`, path(`[${Array(count).fill(`[${n},${n},${n}]`).join()}]`))
{
  const p = player(ours)
  const file = Buffer.from(one(mesh(',"label":"open"')))
  const open = Array.from({ length: 5000 }, () => p.open(file).world)
  same('5000 worlds open at once', new Set(open).size, 5000)
  same('the first of them', p.label(open[0], 0), 'open')
}

console.log(`${files} files (${refused} refused), ${frames} frames, ${vertices} vertices compared, ${different} differ; in ${tied} frames panes at one depth came in another order`)
process.exit(different ? 1 : 0)
