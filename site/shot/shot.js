// Hands what shot.wasm computed to WebGL. The film, its camera and its shaders are all Blood.
const canvas = document.querySelector('#shot'), pause = document.querySelector('#pause'), root = document.documentElement
const LINE = 40, CORNER = 32, DRAW = 128, SCENE = 184, LEVELS = 6

async function start() {
  const gl = canvas.getContext('webgl2', { antialias: false, alpha: false, depth: false, powerPreference: 'high-performance' })
  if (!gl) throw Error('This needs a browser with WebGL2.')
  const response = await fetch(new URL('shot.wasm', document.querySelector('script[src*="shot.js"]').src))
  if (!response.ok) throw Error(`shot.wasm did not load (HTTP ${response.status}).`)
  const { instance: { exports: e } } = await WebAssembly.instantiate(await response.arrayBuffer(), {})
  e.__wasm_call_ctors?.()

  const room = {}
  const need = (name, bytes) => {
    if (!(room[name]?.bytes >= bytes)) {
      if (room[name]) e.blood_free(room[name].at, room[name].bytes)
      room[name] = { at: e.blood_alloc(bytes, 16) >>> 0, bytes }
    }
    return room[name].at
  }
  const film = e.shot_open(), length = e.shot_length()
  const sizesAt = need('sizes', 12)
  e.shot_sizes(film, sizesAt, 3)
  const [lineCount, cornerCount] = new Uint32Array(e.memory.buffer, sizesAt, 3)

  const text = (which) => {
    const at = need('text', 8192), size = e.shot_shader(which, at, 8192)
    return new TextDecoder().decode(new Uint8Array(e.memory.buffer, at, size)).trim()
  }
  const program = (vertex, pixel) => {
    const p = gl.createProgram()
    for (const [type, which] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, pixel]]) {
      const s = gl.createShader(type)
      gl.shaderSource(s, text(which)); gl.compileShader(s); gl.attachShader(p, s)
    }
    gl.linkProgram(p)
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(p) + gl.getAttachedShaders(p).map((s) => gl.getShaderInfoLog(s)).join())
    const at = {}
    for (let i = 0; i < gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); i++) { const { name } = gl.getActiveUniform(p, i); at[name] = gl.getUniformLocation(p, name) }
    return { p, at }
  }
  const line = program(0, 1), face = program(2, 3), shrink = program(4, 5), spread = program(4, 6), finish = program(4, 7), rays = program(4, 15)
  const sheet = program(8, 9), nearest = program(10, 11), drop = program(10, 12), bubble = program(10, 13), light = program(4, 14)

  // Lines are instances, so a part's lines are found by where the attributes begin.
  const buffer = (bytes) => { const b = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, b); if (bytes) gl.bufferData(gl.ARRAY_BUFFER, bytes, gl.STATIC_DRAW); return b }
  const fetched = (name, count, stride) => {
    const at = need(name, count * stride)
    e[`shot_${name}`](film, at, count)
    return new Uint8Array(e.memory.buffer, at, count * stride)
  }
  const lines = buffer(fetched('lines', lineCount, LINE)), faces = buffer(fetched('faces', cornerCount, CORNER)), sparks = buffer()
  for (const name of ['lines', 'faces']) { e.blood_free(room[name].at, room[name].bytes); delete room[name] }
  const lineArray = gl.createVertexArray(), faceArray = gl.createVertexArray(), none = gl.createVertexArray()
  gl.bindVertexArray(lineArray)
  for (const i of [0, 1, 2]) { gl.enableVertexAttribArray(i); gl.vertexAttribDivisor(i, 1) }
  gl.bindVertexArray(faceArray)
  gl.bindBuffer(gl.ARRAY_BUFFER, faces)
  for (const [i, n, at] of [[0, 3, 0], [1, 3, 12], [2, 2, 24]]) { gl.enableVertexAttribArray(i); gl.vertexAttribPointer(i, n, gl.FLOAT, false, CORNER, at) }
  const drawLines = (from, count) => {
    for (const [i, n, at] of [[0, 3, 0], [1, 3, 12], [2, 4, 24]]) gl.vertexAttribPointer(i, n, gl.FLOAT, false, LINE, from * LINE + at)
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, count)
  }

  // Light adds up past white, then spills over, so the picture is kept in half floats.
  const deep = gl.getExtension('EXT_color_buffer_float') || gl.getExtension('EXT_color_buffer_half_float')
  const format = deep ? [gl.RGBA16F, gl.HALF_FLOAT] : [gl.RGBA8, gl.UNSIGNED_BYTE]
  const target = (w, h, depth) => {
    const picture = gl.createTexture(), frame = gl.createFramebuffer()
    gl.bindTexture(gl.TEXTURE_2D, picture)
    gl.texImage2D(gl.TEXTURE_2D, 0, format[0], w, h, 0, gl.RGBA, format[1], null)
    for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v)
    gl.bindFramebuffer(gl.FRAMEBUFFER, frame)
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, picture, 0)
    let store = null
    if (depth) {
      store = gl.createTexture()
      gl.bindTexture(gl.TEXTURE_2D, store)
      gl.texStorage2D(gl.TEXTURE_2D, 1, gl.DEPTH_COMPONENT32F, w, h)
      for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.NEAREST)
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, store, 0)
    }
    return { picture, frame, store, w, h }
  }
  let main, shafts, wet = [], halos = [], px = 1, detail = 1, slow = 0
  function resize() {
    px = Math.min(Math.max(devicePixelRatio || 1, 1.5), 2.5) * detail
    const w = Math.max(Math.round(canvas.clientWidth * px), 1), h = Math.max(Math.round(canvas.clientHeight * px), 1)
    if (main?.w === w && main.h === h) return
    for (const t of [main, shafts, ...halos, ...wet]) if (t) { gl.deleteTexture(t.picture); gl.deleteFramebuffer(t.frame); gl.deleteTexture(t.store) }
    wet = []
    canvas.width = w; canvas.height = h
    main = target(w, h, true)
    shafts = target(Math.max(w >> 1, 1), Math.max(h >> 1, 1))
    halos = Array.from({ length: LEVELS }, (_, i) => target(Math.max(w >> (i + 1), 1), Math.max(h >> (i + 1), 1)))
  }

  // The liquid, over the finished scene: its sheet, its drops, then one pass that bends the scene behind them.
  const VIEW = 160, BLOB = 32, drops = buffer(), dropArray = gl.createVertexArray(), surface = gl.createTexture()
  gl.bindVertexArray(dropArray)
  for (const i of [0, 1]) { gl.enableVertexAttribArray(i); gl.vertexAttribDivisor(i, 1) }
  gl.bindVertexArray(null)
  let side = 0, dropRoom = 0
  if (!deep) e.shot_wet_dry(film)
  function liquid() {
    const at = need('wet', VIEW)
    e.shot_wet(film, at, 1)
    const v = new Float32Array(e.memory.buffer.slice(at, at + VIEW)), [blobs, bubbles, tank, points] = new Uint32Array(v.buffer, 144, 4)
    if (!deep || (!tank && !blobs)) return main
    if (!wet.length) wet = [target(main.w, main.h, true), target(main.w, main.h), ...[0, 1].map(() => target(Math.max(Math.round(main.w / Math.max(px, 1)), 1), Math.max(Math.round(main.h / Math.max(px, 1)), 1)))]
    const [front, out, close, sum] = wet, count = blobs + bubbles
    const use = (p, to, ...reads) => {
      gl.useProgram(p.p)
      gl.bindFramebuffer(gl.FRAMEBUFFER, to.frame); gl.viewport(0, 0, to.w, to.h)
      if (p.at.view) gl.uniformMatrix4fv(p.at.view, false, v, 0, 16)
      if (p.at.lens) gl.uniformMatrix3fv(p.at.lens, false, v, 16, 9)
      if (p.at.eye) gl.uniform3fv(p.at.eye, v, 25, 3)
      gl.uniform4fv(p.at.scale, v, 28, 4)
      if (p.at.mood) gl.uniform4fv(p.at.mood, v, 32, 4)
      reads.forEach(([name, texture], i) => { gl.activeTexture(gl.TEXTURE0 + i); gl.bindTexture(gl.TEXTURE_2D, texture); gl.uniform1i(p.at[name], i) })
    }
    if (count) {
      const from = need('blobs', count * BLOB)
      e.shot_wet_blobs(film, from, count)
      gl.bindVertexArray(dropArray); gl.bindBuffer(gl.ARRAY_BUFFER, drops)
      if (count > dropRoom) gl.bufferData(gl.ARRAY_BUFFER, (dropRoom = Math.max(count, 4096)) * BLOB, gl.DYNAMIC_DRAW)
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, new Uint8Array(e.memory.buffer, from, count * BLOB))
    }
    const splat = (p, first, n, wide) => {
      gl.uniform1f(p.at.wide, wide)
      for (const i of [0, 1]) gl.vertexAttribPointer(i, 4, gl.FLOAT, false, BLOB, first * BLOB + i * 16)
      gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, n)
    }
    gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE)
    if (bubbles) {
      use(bubble, main)
      gl.enable(gl.DEPTH_TEST); gl.depthMask(false); gl.depthFunc(gl.LEQUAL)
      splat(bubble, blobs, bubbles, 1)
    }
    if (tank) {
      const from = need('surface', points * points * 16)
      e.shot_wet_surface(film, from, points * points)
      gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, surface)
      if (side !== points) {
        side = points
        gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA16F, side, side)
        for (const k of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, k, gl.CLAMP_TO_EDGE)
        for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.LINEAR)
      }
      gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, side, side, gl.RGBA, gl.FLOAT, new Float32Array(e.memory.buffer, from, side * side * 4))
    }
    use(sheet, front, ['surface', surface], ['depth', main.store])
    gl.disable(gl.BLEND); gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.depthFunc(gl.LEQUAL)
    gl.clearColor(1e4, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT)
    if (tank) { gl.bindVertexArray(none); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, side * 2, side + 3) }
    gl.disable(gl.DEPTH_TEST); gl.enable(gl.BLEND); gl.bindVertexArray(dropArray)
    use(nearest, close)
    gl.clear(gl.COLOR_BUFFER_BIT)
    gl.blendEquation(gl.MIN)
    if (blobs) splat(nearest, 0, blobs, 2.4)
    gl.blendEquation(gl.FUNC_ADD)
    use(drop, sum, ['front', front.picture], ['depth', main.store], ['close', close.picture])
    gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT)
    if (blobs) splat(drop, 0, blobs, 2.4)
    gl.disable(gl.BLEND); gl.bindVertexArray(none)
    use(light, out, ['front', front.picture], ['depth', main.store], ['picture', main.picture], ['close', close.picture], ['drops', sum.picture])
    gl.uniform1i(light.at.tank, tank)
    gl.drawArrays(gl.TRIANGLES, 0, 3)
    gl.enable(gl.BLEND)
    return out
  }

  function draw(t, passed) {
    resize()
    const wide = canvas.clientWidth, high = canvas.clientHeight
    const sceneAt = need('scene', SCENE)
    e.shot_step(film, t, passed, wide, high, sceneAt, 1)
    const scene = new Float32Array(e.memory.buffer.slice(sceneAt, sceneAt + SCENE)), [draws, inSpace, onGlass] = new Uint32Array(scene.buffer, 132, 3)
    const near = scene[32], sunlight = scene.subarray(42, 46)
    const everywhere = (p) => { gl.uniform4fv(p.at.boost, scene, 36, 4); gl.uniform2fv(p.at.lens, scene, 40, 2) }
    const drawsAt = need('draws', Math.max(draws, 1) * DRAW), sparksAt = need('sparks', Math.max(inSpace + onGlass, 1) * LINE)
    e.shot_draws(film, drawsAt, draws)
    e.shot_sparks(film, sparksAt, inSpace + onGlass)
    const f = new Float32Array(e.memory.buffer, drawsAt, draws * 32), u = new Uint32Array(e.memory.buffer, drawsAt, draws * 32)
    gl.bindBuffer(gl.ARRAY_BUFFER, sparks)
    gl.bufferData(gl.ARRAY_BUFFER, new Uint8Array(e.memory.buffer, sparksAt, (inSpace + onGlass) * LINE), gl.STREAM_DRAW)

    gl.bindFramebuffer(gl.FRAMEBUFFER, main.frame)
    gl.viewport(0, 0, main.w, main.h)
    gl.depthMask(true); gl.clearColor(0, 0, 0, 1); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT)
    gl.enable(gl.DEPTH_TEST); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE)

    // Faces twice: first only how far, then the light on whichever is nearest.
    gl.useProgram(face.p); gl.bindVertexArray(faceArray)
    gl.uniform1f(face.at.near, near); everywhere(face)
    for (const color of [false, true]) {
      gl.colorMask(color, color, color, color); gl.depthMask(!color); gl.depthFunc(gl.LEQUAL)
      for (let i = 0, o = 0; i < draws; i++, o += 32) {
        if (!u[o + 27] || (!color && (f[o + 21] <= 0 || f[o + 20] < 0.25))) continue
        gl.uniformMatrix4fv(face.at.view, false, f, o, 16)
        gl.uniform3fv(face.at.eye, f, o + 16, 3)
        gl.uniform1f(face.at.grow, f[o + 19]); gl.uniform1f(face.at.gain, f[o + 20]); gl.uniform1f(face.at.fill, f[o + 21]); gl.uniform1f(face.at.flash, f[o + 23]); gl.uniform3fv(face.at.sun, f, o + 28, 3); gl.uniform1f(face.at.ground, f[o + 31])
        gl.drawArrays(gl.TRIANGLES, u[o + 26], u[o + 27])
      }
    }
    // Lines twice: those in the open, then those behind something, faintly.
    gl.useProgram(line.p); gl.bindVertexArray(lineArray)
    gl.uniform2f(line.at.screen, main.w, main.h); gl.uniform1f(line.at.px, px); gl.uniform1f(line.at.near, near); everywhere(line)
    for (const [test, veil] of [[gl.LEQUAL, 1], [gl.GREATER, 0.1]]) {
      gl.depthFunc(test); gl.uniform1f(line.at.veil, veil)
      gl.bindBuffer(gl.ARRAY_BUFFER, lines)
      for (let i = 0, o = 0; i < draws; i++, o += 32) {
        if (!u[o + 25]) continue
        gl.uniformMatrix4fv(line.at.view, false, f, o, 16)
        gl.uniform1f(line.at.grow, f[o + 19]); gl.uniform1f(line.at.gain, f[o + 20]); gl.uniform1f(line.at.wave, f[o + 22]); gl.uniform1f(line.at.flash, f[o + 23]); gl.uniform3fv(line.at.sun, f, o + 28, 3); gl.uniform1f(line.at.ground, f[o + 31])
        drawLines(u[o + 24], u[o + 25])
      }
      gl.uniform1f(line.at.grow, 2); gl.uniform1f(line.at.gain, 1); gl.uniform1f(line.at.wave, -1); gl.uniform1f(line.at.flash, 0); gl.uniform1f(line.at.ground, 0)
      gl.bindBuffer(gl.ARRAY_BUFFER, sparks)
      gl.uniformMatrix4fv(line.at.view, false, scene, 0, 16)
      if (inSpace) drawLines(0, inSpace)
    }
    gl.disable(gl.DEPTH_TEST)
    const shown = liquid()
    gl.bindFramebuffer(gl.FRAMEBUFFER, shown.frame); gl.viewport(0, 0, main.w, main.h)
    gl.useProgram(line.p); gl.bindVertexArray(lineArray); gl.bindBuffer(gl.ARRAY_BUFFER, sparks)
    gl.uniform1f(line.at.veil, 1); gl.uniform1f(line.at.near, 0.001); gl.uniform4f(line.at.boost, 0, 0, 1, 0)
    gl.uniformMatrix4fv(line.at.view, false, scene, 16, 16)
    if (onGlass) drawLines(inSpace, onGlass)

    // The halo: halve the picture six times, then add the halves back up.
    gl.bindVertexArray(none)
    const pass = (p, from, to, blend) => {
      gl[blend ? 'enable' : 'disable'](gl.BLEND)
      gl.useProgram(p.p)
      gl.bindFramebuffer(gl.FRAMEBUFFER, to?.frame ?? null)
      gl.viewport(0, 0, to?.w ?? main.w, to?.h ?? main.h)
      gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, from.picture)
      gl.uniform1i(p.at.picture, 0)
      if (p.at.texel) gl.uniform2f(p.at.texel, 1 / from.w, 1 / from.h)
    }
    for (let i = 0; i < LEVELS; i++) { pass(shrink, i ? halos[i - 1] : shown, halos[i]); gl.drawArrays(gl.TRIANGLES, 0, 3) }
    for (let i = LEVELS - 1; i > 0; i--) { pass(spread, halos[i], halos[i - 1], true); gl.drawArrays(gl.TRIANGLES, 0, 3) }
    gl.disable(gl.BLEND); gl.useProgram(rays.p)
    gl.bindFramebuffer(gl.FRAMEBUFFER, shafts.frame); gl.viewport(0, 0, shafts.w, shafts.h)
    if (sunlight[2] > 0) {
      gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, main.store)
      gl.uniform1i(rays.at.depth, 0); gl.uniform4fv(rays.at.sunlight, sunlight); gl.uniform2f(rays.at.screen, main.w, main.h)
      gl.drawArrays(gl.TRIANGLES, 0, 3)
    } else gl.clear(gl.COLOR_BUFFER_BIT)
    pass(finish, shown, null)
    gl.activeTexture(gl.TEXTURE2); gl.bindTexture(gl.TEXTURE_2D, shafts.picture); gl.uniform1i(finish.at.rays, 2)
    gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, halos[0].picture)
    gl.uniform1i(finish.at.halo, 1); gl.uniform1f(finish.at.time, t)
    if (finish.at.screen) gl.uniform2f(finish.at.screen, main.w, main.h)
    gl.drawArrays(gl.TRIANGLES, 0, 3)
    return { draws, inSpace, onGlass }
  }

  const asked = parseFloat(new URLSearchParams(location.search).get('t'))
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches
  let t = Number.isFinite(asked) ? asked : calm ? 32 : 0, playing = !calm && !Number.isFinite(asked), last = 0, queued = 0, seen = true, held = null, settle = 0
  const label = () => { pause.textContent = playing ? 'hold' : 'play'; pause.setAttribute('aria-pressed', String(!playing)) }
  function frame(now) {
    queued = 0
    const passed = last ? Math.min((now - last) / 1000, 0.1) : 0
    last = now
    if (playing) t = (t + passed) % length
    // Forty slow frames in a row: draw fewer pixels.
    slow = passed > 0.028 ? slow + 1 : 0
    if (slow > 40 && detail > 0.5) { detail *= 0.75; slow = 0 }
    settle = Math.max(settle - passed, 0)
    draw(t, passed)
    if (seen && (playing || held || settle)) wake()
    else last = 0
  }
  function wake() { queued ||= requestAnimationFrame(frame) }
  const toggle = () => { playing = !playing; label(); wake() }

  pause.hidden = false
  pause.addEventListener('click', toggle)
  addEventListener('keydown', (k) => {
    if (k.target.closest?.('a, button, input, textarea') || k.metaKey || k.ctrlKey || k.altKey) return
    if (k.code === 'Space' && seen && scrollY < innerHeight / 2) { k.preventDefault(); toggle() }
  })
  canvas.addEventListener('pointerdown', (p) => { held = [p.clientX, p.clientY]; canvas.setPointerCapture(p.pointerId); e.shot_turn(film, 0, 0, 1); wake() })
  canvas.addEventListener('pointermove', (p) => {
    if (!held) return
    e.shot_turn(film, p.clientX - held[0], p.clientY - held[1], 1)
    held = [p.clientX, p.clientY]
  })
  const release = () => { if (held) { held = null; settle = 4; e.shot_turn(film, 0, 0, 0); wake() } }
  canvas.addEventListener('pointerup', release)
  canvas.addEventListener('pointercancel', release)
  new ResizeObserver(wake).observe(canvas)
  new IntersectionObserver(([x]) => { seen = x.isIntersecting; if (seen) wake() }).observe(canvas)
  canvas.addEventListener('webglcontextlost', () => fail(Error('The graphics card let go of this page. Reload to start again.')))
  label()
  wake()
  return { at: (time) => { playing = false; label(); t = time; return draw(time, 0) }, length, lines: lineCount, triangles: cornerCount / 3, pixels: gl }
}

function fail(error) {
  root.classList.add('still')
  const said = document.querySelector('#error')
  said.textContent = error.message
  said.hidden = false
  pause.hidden = true
}

// Just after a deploy, this script and shot.wasm can come from different versions. Load once more before giving up.
const again = 'shot-again', stored = (act) => { try { return act(sessionStorage) } catch { return true } }
window.__shot = start()
window.__shot.then(() => stored((s) => s.removeItem(again)), (error) => {
  if (stored((s) => s.getItem(again) || !navigator.onLine)) return fail(error)
  stored((s) => s.setItem(again, '1'))
  setTimeout(() => location.reload(), 3000)
})
