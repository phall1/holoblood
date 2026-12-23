// Wasm-only timing, without a browser's coarse clock: node packages/player/bench.mjs [player.wasm ...]
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'

const root = fileURLToPath(new URL('../../', import.meta.url))
// 100 meshes of 1,000 triangles, each keyed for position and colour.
const face = (i) => [[i % 30, i / 30, 0], [i % 30 + 1, i / 30, 0], [i % 30, i / 30 + 1, i % 7]].map((p) => p.map((n) => n / 300))
const soup = Array.from({ length: 1000 }, (_, f) => face(f)).flat()
const meshes = (data) => Object.fromEntries(Array.from({ length: 100 }, (_, i) => [`m${i}`, { kind: 'mesh', label: `m${i}`, color: '#20ddff', data: { points: soup, ...data(i) } }]))
const slide = (i) => ({ keyframes: [{ time: 0, position: [i / 50 - 1, 0, 0], ease: 'smooth' }, { time: 2, position: [1 - i / 50, 0.5, 0], color: '#ff8030' }] })
const morph = () => ({ keyframes: [{ time: 0, points: soup }, { time: 2, points: soup.map(([x, y, z]) => [y, x, z + 0.1]) }] })
const file = (entities) => Buffer.from(JSON.stringify({ format: 'holorune.world/1', world: { speed: 1, entities } }))
const files = {
  'bubble-sort': readFileSync(`${root}player/web/bubble-sort.json`),
  bridge: readFileSync(`${root}player/web/bridge.json`),
  '100k triangles': file(meshes(slide)),
  '100k see-through': file(meshes((i) => ({ ...slide(i), opacity: 0.5 }))),
  '100k morphing': file(Object.fromEntries(Object.entries(meshes(morph)).slice(0, 80))),
}
// The machine is seldom quiet, so the builds take turns and the best of many runs counts.
const paths = process.argv.slice(2)
if (!paths.length) paths.push(`${root}build/player/player.wasm`, `${root}player/web/player.wasm`)
const timed = (best, run) => { const began = performance.now(); run(); return Math.min(best, performance.now() - began) }

/** One build with one file open. */
function start(path, file) {
  const { exports: e } = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(path)), {})
  e.__wasm_call_ctors?.()
  const src = e.holo_alloc(file.length, 16) >>> 0, why = e.holo_alloc(1024, 16) >>> 0, frame = e.holo_alloc(24, 16) >>> 0
  new Uint8Array(e.memory.buffer).set(file, src)
  const run = { path, opened: Infinity, drew: Infinity, count: 0 }
  run.open = () => { run.opened = timed(run.opened, () => { run.world = e.holo_open(src, file.length, why, 1024) }) }
  run.draw = (i) => {
    if (!run.out) {
      e.holo_draw(run.world, 1000, 600, frame, 1)
      run.count = new DataView(e.memory.buffer).getUint32(frame + 8, true)
      run.out = e.holo_alloc(run.count * 32, 16) >>> 0
    }
    run.drew = timed(run.drew, () => { e.holo_seek(run.world, i / 150); e.holo_draw(run.world, 1000, 600, frame, 1); e.holo_vertices(run.world, run.out, run.count) })
  }
  return run
}

for (const path of paths) {
  const bytes = readFileSync(path)
  console.log(`${path}: ${bytes.length} bytes, ${gzipSync(bytes, { level: 9 }).length} gzip`)
}
for (const [name, file] of Object.entries(files)) {
  const runs = paths.map((path) => start(path, file))
  for (let i = 0; i < (file.length > 2e7 ? 4 : 12); i++) for (const run of runs) run.open()
  for (let i = 0; i < 300; i++) for (const run of runs) run.draw(i)
  console.log(`${name}: ${(file.length / 1024).toFixed(0)} KB, ${runs[0].count} vertices`)
  for (const { path, opened, drew } of runs) console.log(`  open ${opened.toFixed(2)} ms, frame ${drew.toFixed(4)} ms  ${path.replace(root, '')}`)
}
