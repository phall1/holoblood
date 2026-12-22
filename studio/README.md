# HoloRune Studio

Compile a trusted local `holorune.world/1` export or a self-contained GLB 2.0
into a single interactive HTML file. Requires Node.js 22+, npm and a WebGL 2
browser. Install dependencies once. The CLI and generated file run offline.
Open the printed `file:` URL directly; no server is needed.

```sh
# From the repository root, with holo and jq on PATH:
npm ci --prefix studio
jq '{create:true,steps:[{op:"terrain",input:.}]}' terrain/rainier.json | holo -s studio-rainier run -
holo -s studio-rainier export > rainier.world.json
node studio/render.mjs rainier.world.json -o rainier.html
# Or use your own embedded GLB:
node studio/render.mjs model.glb -o model.html
```

Use a fresh session name for `create:true` and a new output path for each
build. The page contains model geometry, labels and source information.
Review those and the asset license before sharing.

Drag to orbit, scroll to zoom and right-drag to pan. Click a surface or
choose a mesh to inspect it, then **Fit selection** to frame it. **Fit all**
restores the overview. Adjust light azimuth and exposure or move the
cutaway inward from +X. **Save PNG** captures the current canvas, including
selection tint and clipping, at the viewer resolution (up to 2× pixel ratio).

## Scope

- Static physical `mesh` entities only. Local `data.points` triangle triples
  are translated by `position`; hidden, graph-only and missing entities are
  skipped. The viewer uses its own camera and lights. It retains GPU geometry
  and redraws on interaction. Meshes use face normals, entity colors and
  preset roughness/metalness.
- Terrain uses the actual exported triangles, including holes and existing
  exaggeration. Shared vertices get smooth normals; radial height across
  the loaded tiles drives the low-to-light color ramp. Fitting terrain
  rotates local up to +Y. For a small patch in a mixed world, select its
  ID and fit it. The [Rainier sample](../terrain/README.md) is coarse and
  misses the summit. Keep [provider credits](../terrain/ATTRIBUTION.txt)
  alongside shared renders; the PNG omits the attribution panel.
- GLB uses the default scene and embedded materials. Use uncompressed
  triangle meshes and embedded PNG/JPEG textures. No external files,
  Draco, Meshopt, KTX2, animation playback or section caps.

## Verification and dependencies

`npm test --prefix studio` uses `../target/debug/holo` relative to this
directory, or set `HOLO` to the executable path. Install test Chromium
once with `studio/node_modules/.bin/playwright install chromium`. The test
creates a temporary Rainier session, exports it, builds both input types
and checks picking, clipping and PNG pixel coverage in offline Chromium.
It enables SwiftShader for headless WebGL.

The generated page embeds [Three.js 0.188.0](https://github.com/mrdoob/three.js)
and its MIT license. [esbuild](https://github.com/evanw/esbuild) (MIT)
bundles the viewer locally; [Playwright](https://github.com/microsoft/playwright)
(Apache-2.0) is test-only. See `package-lock.json` for pinned dependencies.
Rainier uses USGS SRTM and GMTED2010 via Mapzen Terrain Tiles on AWS.
