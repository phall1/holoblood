# HoloBlood player

Plays `holoblood.world/1` files in a browser. The file is the artifact; one copy
of the player serves any number of them.

```html
<script src="PLAYER/gpu.js"></script>
<script src="PLAYER/player.js" data-src="NAME.json"></script>
```

Put those in the `body` of a page of their own, or an iframe: the player fills
the page. `web/index.html?src=NAME.json` does the same without writing one.
Drag to orbit, scroll to zoom, **R** resets, **Space** plays or pauses.

## What it plays

Meshes and paths, with `position`, `color`, `points` and camera keyframes,
`opacity`, `wireframe`, `hidden`, `missing`, and the style's `background` and
`ink`. It follows the engine's validation rules for what it draws, also refuses
repeated or unknown keys, and names the line, column or entity at fault.

- Other visible kinds, density layers, the graph view and `.holo` programs are
  refused with a message. Use the native viewer for those.
- Links, bloom and decorative motion are left out, with a note on the page.
  The selection ring is left out without one.
- Labels show through objects in front of them. A label that finds no room is
  hidden.

## How it works

[`packages/player`](../packages/player) reads the file into typed values, runs the clock and camera, and writes
clip-space vertices and label positions into linear memory. It has no imports.
`web/gpu.js` submits the vertices to WebGPU, or WebGL2 without it.
`web/player.js` handles files, input and label elements.

Hosts must serve `.wasm` and the world file with `Access-Control-Allow-Origin: *`
when the page is sandboxed without `allow-same-origin`.

## Build and check

```sh
blood test packages/player
packages/player/build.sh           # player/web/player.wasm; needs Clang, wasm-ld and Binaryen
node player/check.mjs              # needs npm ci --prefix atlas and Chrome; writes player/shots/
node packages/player/compare.mjs   # against the last Rust player; run tools/rust-reference first
```

`check.mjs` opens the player in a sandboxed iframe on both graphics backends and
compares it with native renders in `refs/`. `demo/bubble-sort.js` and
`demo/bridge.js` generate its two worlds.
