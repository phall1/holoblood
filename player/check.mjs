// Opens the built player in Chrome inside a sandboxed, opaque-origin iframe and checks it.
//   node player/check.mjs    (after npm ci --prefix atlas; uses installed Chrome)
import { createServer } from 'node:http'
import { mkdir, readFile, writeFile } from 'node:fs/promises'
import { gzipSync } from 'node:zlib'
import { join, normalize } from 'node:path'
import { fileURLToPath } from 'node:url'
import { createRequire } from 'node:module'

const here = fileURLToPath(new URL('.', import.meta.url)), web = join(here, 'web')
const require = createRequire(process.env.PLAYWRIGHT ?? join(here, '../atlas/package.json'))
const { chromium } = require('playwright-core')
const refs = join(here, 'refs')
const types = { html: 'text/html', js: 'text/javascript', json: 'application/json', wasm: 'application/wasm', png: 'image/png' }

const sort = await readFile(join(web, 'bubble-sort.json'), 'utf8')
const T = [[0, 0, 0], [0.5, 0, 0], [0, 0.5, 0]]
const file = (entities, rest = {}) => JSON.stringify({ format: 'holoblood.world/1', world: { entities, ...rest } })
const mesh = (rest = {}, data = {}) => ({ kind: 'mesh', label: 'M', color: '#20ddff', data: { points: T, ...data }, ...rest })
const made = {
  '/web/shot.json': file({ a: mesh(), s: { kind: 'panel', hidden: true, data: { camera_keyframes: [{ time: 0, yaw: 0, distance: 4 }, { time: 2, yaw: 1 }] } } }),
  '/web/epoch.json': file({ a: mesh({}, { keyframes: [{ time: 1.7e9, position: [-1, 0, 0] }, { time: 1.7e9 + 10, position: [1, 0, 0] }] }) }),
  '/web/paper.json': file({ a: mesh({ links: ['b'] }), b: mesh({ position: [0.6, 0, 0] }) }, { style: { paper: true, background: '#f6f4ee', ink: '#205e51' } }),
  '/web/crowd.json': file(Object.fromEntries(Array.from({ length: 1500 }, (_, i) => [`b${i}`,
    mesh({ label: `item ${i}`, position: [(i % 50) / 25 - 1, Math.floor(i / 50) / 20 - 0.7, 0] }, { points: T.map((p) => p.map((v) => v * 0.05)) })]))),
  '/web/blocked.json': sort,
  '/web/truncated.json': sort.slice(0, 9000),
  '/web/unsupported.json': '{"format":"holoblood.world/1","world":{"entities":{"earth":{"kind":"globe"}}}}',
}
const server = createServer(async (request, response) => {
  const { pathname, search } = new URL(request.url, 'http://x')
  const cors = pathname.endsWith('/blocked.json') ? {} : { 'access-control-allow-origin': '*' }
  const send = (status, type, body) => response.writeHead(status, { 'content-type': type, ...cors }).end(body)
  if (pathname === '/') {
    return send(200, 'text/html', `<!doctype html><style>*{margin:0}iframe{border:0;width:100vw;height:100vh;display:block}</style><iframe sandbox="allow-scripts" src="/web/index.html${search}"></iframe>`)
  }
  if (pathname === '/favicon.ico') return send(204, 'text/plain', '')
  if (made[pathname]) return send(200, 'application/json', made[pathname])
  const path = normalize(pathname)
  const file = path.startsWith('/web/') ? join(here, path) : path.startsWith('/ref/') ? join(refs, path.slice(5)) : null
  const body = file && await readFile(file).catch(() => null)
  if (!body) return send(404, 'text/plain', 'not found')
  send(200, types[file.split('.').pop()] ?? 'application/octet-stream', body)
}).listen(0, '127.0.0.1')
await new Promise((done) => server.once('listening', done))
const origin = `http://127.0.0.1:${server.address().port}`

const failures = []
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failures.push(what) }
await mkdir(join(here, 'shots'), { recursive: true })

/** One browser page with the player for `src` in its iframe, and everything it complained about. */
async function open(context, src) {
  const page = await context.newPage(), complaints = []
  page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') complaints.push(m.text()) })
  page.on('pageerror', (e) => complaints.push(e.message))
  await page.goto(`${origin}/?src=${src}`)
  const frame = page.frames()[1]
  await frame.waitForFunction(() => window.__player)
  const outcome = await frame.evaluate(() => window.__player.ready.then(() => 'ready', (e) => e.message))
  return { page, frame, complaints, outcome }
}

/** Waits until what the page last drew has had a frame to reach the screen. */
const painted = (frame) => frame.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 50)))))

/** Share of pixels that differ visibly from a native reference, with labels and controls hidden. */
async function difference(page, frame, name, ref) {
  await frame.addStyleTag({ content: '.label, form { visibility: hidden }' }).then((tag) => tag.evaluate((node) => { node.id = 'bare' }))
  await painted(frame)
  const shot = (await page.screenshot()).toString('base64')
  await frame.evaluate(() => document.querySelector('#bare').remove())
  return page.evaluate(async ([shot, ref]) => {
    const pixels = async (src) => {
      const image = new Image()
      image.src = src
      await image.decode()
      const canvas = new OffscreenCanvas(1000, 600), g = canvas.getContext('2d')
      g.drawImage(image, 0, 0)
      return g.getImageData(0, 0, 1000, 600).data
    }
    const [a, b] = await Promise.all([pixels(`data:image/png;base64,${shot}`), pixels(ref)])
    let off = 0
    for (let i = 0; i < a.length; i += 4) if (Math.max(...[0, 1, 2].map((k) => Math.abs(a[i + k] - b[i + k]))) > 24) off++
    return off / 600000
  }, [shot, `/ref/${ref}`])
}

for (const backend of ['webgpu', 'webgl2']) {
  const browser = await chromium.launch({ channel: 'chrome', args: backend === 'webgpu' ? ['--enable-unsafe-webgpu'] : [] })
  const context = await browser.newContext({ viewport: { width: 1000, height: 600 } })
  if (backend === 'webgl2') await context.addInitScript(() => Object.defineProperty(Navigator.prototype, 'gpu', { value: undefined }))
  const tag = backend === 'webgpu' ? '' : '-webgl2'

  const world = await open(context, 'bubble-sort.json')
  check(world.outcome === 'ready', `${backend}: bubble-sort opens in an opaque-origin iframe (${world.outcome})`)
  check(await world.frame.evaluate(() => self.origin === 'null'), `${backend}: the iframe's origin is opaque`)
  check(await world.frame.evaluate(() => document.querySelector('button').textContent) === 'Pause', `${backend}: plays on load, as the file says`)
  for (const time of [0, 5, 9.5]) {
    await world.frame.evaluate((t) => window.__player.seek(t), time)
    await painted(world.frame)
    await world.page.screenshot({ path: join(here, `shots/sort-${time}${tag}.png`) })
    const labels = await world.frame.evaluate(() => [...document.querySelectorAll('.label:not([hidden])')]
      .map((l) => [l.textContent, l.getBoundingClientRect().x]).sort((a, b) => a[1] - b[1]).map(([text]) => text).join(' '))
    const want = { 0: '7 2 9 4 1 8 3 6 5 10', 9.5: '1 2 3 4 5 6 7 8 9 10' }[time]
    check(want ? labels === want : labels.split(' ').length === 10, `${backend}: labels at ${time} s, left to right: ${labels}`)
    const off = await difference(world.page, world.frame, tag, `ref-sort-${time}.png`)
    check(off < 0.01, `${backend}: ${(off * 100).toFixed(2)}% of pixels differ from ref-sort-${time}.png`)
  }

  // Input, through real events.
  const state = () => world.frame.evaluate(() => ({ time: document.querySelector('input').valueAsNumber, playing: document.querySelector('button').textContent === 'Pause',
    label: document.querySelector('.label').style.transform }))
  const rest = await state()
  await world.page.mouse.move(500, 200); await world.page.mouse.down(); await world.page.mouse.move(620, 240, { steps: 4 }); await world.page.mouse.up()
  await world.page.waitForTimeout(60)
  const turned = await state()
  await world.page.mouse.wheel(0, 300); await world.page.waitForTimeout(60)
  const zoomed = await state()
  await world.page.screenshot({ path: join(here, `shots/sort-orbit${tag}.png`) })
  await world.page.keyboard.press('r'); await world.page.waitForTimeout(60)
  check(turned.label !== rest.label && zoomed.label !== turned.label && (await state()).label === rest.label, `${backend}: drag orbits, wheel zooms, R resets`)
  await world.page.keyboard.press('Space'); await world.page.waitForTimeout(700)
  const played = await state()
  check(played.playing && played.time > 0.3 && played.time < 1.5, `${backend}: Space plays from the start (${played.time.toFixed(2)} s after 0.7 s)`)
  await world.page.waitForTimeout(2500)
  await world.page.keyboard.press('Space')
  const slider = await world.frame.locator('input').boundingBox()
  await world.page.mouse.click(slider.x + slider.width / 2, slider.y + slider.height / 2); await world.page.waitForTimeout(60)
  const sought = await state()
  check(!sought.playing && Math.abs(sought.time - 4.75) < 0.1, `${backend}: the slider seeks (${sought.time.toFixed(2)} s)`)
  check(world.complaints.length === 0, `${backend}: no console errors ${world.complaints.join(' | ')}`)
  console.log(`     bubble-sort stats ${JSON.stringify(await world.frame.evaluate(() => window.__player.stats()))}`)

  const bridge = await open(context, 'bridge.json')
  check(bridge.outcome === 'ready', `${backend}: bridge opens (${bridge.outcome})`)
  await bridge.page.screenshot({ path: join(here, `shots/bridge${tag}.png`) })
  const off = await difference(bridge.page, bridge.frame, tag, 'ref-bridge.png')
  check(off < 0.01, `${backend}: ${(off * 100).toFixed(2)}% of pixels differ from ref-bridge.png`)
  await bridge.frame.evaluate(() => { for (let i = 0; i < 120; i++) window.__player.seek(0) })
  check(bridge.complaints.length === 0, `${backend}: no console errors ${bridge.complaints.join(' | ')}`)
  const stats = await bridge.frame.evaluate(() => window.__player.stats())
  check(stats.backend === backend, `${backend}: is the backend in use`)
  console.log(`     bridge stats ${JSON.stringify(stats)}`)

  // Worlds that caught earlier versions out.
  const shot = await open(context, 'shot.json')
  const spot = () => shot.frame.evaluate(() => document.querySelector('.label').style.transform)
  const still = await spot()
  await shot.page.mouse.move(500, 200); await shot.page.mouse.down(); await shot.page.mouse.move(620, 240, { steps: 4 }); await shot.page.mouse.up()
  await shot.page.waitForTimeout(60)
  check(await spot() !== still, `${backend}: a drag turns a camera the file moves`)
  const epoch = await open(context, 'epoch.json')
  const ends = await epoch.frame.evaluate(() => [slider.min, slider.max].map(Number))
  check(ends[0] === 1.7e9 && ends[1] === 1.7e9 + 10, `${backend}: the slider spans real timestamps (${ends})`)
  const paper = await open(context, 'paper.json')
  const look = await paper.frame.evaluate(() => [getComputedStyle(document.querySelector('.label')).color, document.querySelector('#note').hidden])
  check(look[0] === 'rgb(27, 28, 30)' && look[1] === false, `${backend}: dark labels on paper, and a note about links (${look})`)
  await paper.page.screenshot({ path: join(here, `shots/paper${tag}.png`) })
  const crowd = await open(context, 'crowd.json')
  const jam = await crowd.frame.evaluate(() => {
    const began = performance.now()
    for (let i = 0; i < 10; i++) window.__player.seek(0)
    const ys = [...document.querySelectorAll('.label:not([hidden])')].map((l) => l.getBoundingClientRect().y)
    return { ms: (performance.now() - began) / 10, count: ys.length, top: Math.min(...ys) }
  })
  check(jam.ms < 20 && jam.count > 50 && jam.top > -40, `${backend}: 1500 labels: ${jam.count} fit, ${jam.ms.toFixed(1)} ms a frame`)
  for (const { page } of [shot, epoch, paper, crowd]) await page.close()

  for (const [src, words] of [['truncated.json', /not a valid holoblood.world\/1 file/], ['unsupported.json', /"earth" has kind "globe"/], ['absent.json', /HTTP 404/], ['blocked.json', /Access-Control-Allow-Origin/]]) {
    const bad = await open(context, src)
    const shown = await bad.frame.locator('#error').innerText()
    check(await bad.frame.locator('#error').isVisible() && words.test(shown), `${backend}: ${src} says: ${shown}`)
    if (src === 'truncated.json') await bad.page.screenshot({ path: join(here, `shots/error${tag}.png`) })
    await bad.page.close()
  }
  await browser.close()
}
server.close()

for (const name of ['player.wasm', 'player.js', 'gpu.js', 'index.html']) {
  const bytes = await readFile(join(web, name))
  console.log(`     ${name}: ${bytes.length} bytes, ${gzipSync(bytes, { level: 9 }).length} gzip`)
}
if (failures.length) { console.error(`${failures.length} failed`); process.exit(1) }
console.log('all checks passed')
