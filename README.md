# HoloRune

HoloRune is an embeddable engine for turning computation into interactive media.
An agent or host supplies a numeric program, time and inputs. The host chooses
how to use its outputs. The same signals can drive geometry, audio or another computation.

[Explore a running graph and its visual diff](https://holorune.phall.io)

The homepage runs two copies of [portrait.holo](demo/portrait.holo) in
lockstep. Change a constant to compare definition addresses and shapes at
the same rotation. The execution strip uses the core's `inspect` trace:
step once to see the state-dependent work, then repeat to see cache reuse.
The viewer maps node names to positions and builds a second numeric program
from `args` and `next` to draw the connections. Expand **Inspect the running
programs** to download either curve, the latest patch or the wiring.

## Compare two Earth observations

Build `holo` with `cargo build --release --locked`. Use `target/release/holo`
for the commands below if it is not on PATH. The [Aral Sea study](vision/README.md)
includes the two NASA Earth Observatory images and reproducible comparison products.

```sh
holo compare vision/examples/aral/result -o aral.html --title "Aral Sea" \
  --before "25 August 2000" --after "19 August 2014" \
  --credit "NASA Earth Observatory · Terra MODIS"
```

Open `aral.html` offline. Drag the divider, zoom, switch to Changes and click
an image point. Add a note and choose **Export case**. The downloaded file is
a plan for a fresh session. **Report** saves the measurement details and notes.

```sh
holo -s aral run ~/Downloads/comparison.plan.json
holo -s aral show
echo '{"steps":[{"op":"case","input":{"action":"report","case":"comparison"}}]}' | holo -s aral run -
```

The pair has 148 inliers in 169 matches and a 0.41 px median registration
error. Of 516,981 comparable pixels, 48,390 show strong differences and 47,769
are uncertain. Clouds, annotations and registration error can all contribute.
The case cites the originals by digest. Retain the originals and report;
case JSON does not contain image bytes. The packager checks embedded PNGs
against the report and recounts mask classes. Those checks detect mix-ups;
they cannot authenticate the report's author.

For another pair, use `uv run --project vision --locked vision/cli.py compare
BEFORE AFTER --out NEW_DIRECTORY`, then `holo compare NEW_DIRECTORY -o review.html`.
Only accepted registrations can be packaged. Use imagery you have permission to analyze.

## Play a world in the browser

```sh
holo -s sort open
holo -s sort script demo/bubble-sort.js
holo -s sort export > player/web/sort.json
python3 -m http.server -d player/web 8000   # open http://localhost:8000/?src=sort.json
```

The exported file is the artifact; the [player](player/README.md) is 60 KB of
gzipped Wasm that any page can share. It plays meshes, paths, keyframes and
camera moves, and says so when a file needs the native viewer.

## Choose a workspace

Run `holo describe workspaces` for entry points. These tools use local files;
the browser and Python tools have separate dependency sets.

| Investigation | Open |
|---|---|
| Navigate geography across scales | [Atlas](atlas/README.md) — local globe and cities, optional network tiles for streets, terrain, buildings and NASA imagery |
| Share an animated mesh or path world | [Player](player/README.md) — one small module for any page; WebGPU or WebGL2 |
| Inspect a mesh or terrain | [Studio](studio/README.md) — retained WebGL geometry, material lighting, shadows, section plane and PNG export |
| Rank references and compare imagery | [Vision](vision/README.md) — SIFT correspondences, geometric rejection and aligned differences |
| Search by meaning, read text and inspect detections | [Perception](perception/README.md) — local models downloaded separately; segmentation restricted to noncommercial research/evaluation |
| Compare a skyline with terrain or fit a calibrated camera | [GeoVision](geovision/README.md) — candidate headings, ambiguity diagnostics and held-out control points |
| Reconstruct a measured surface | [Stereo](reconstruction/README.md) — rectified pairs, disparity, PLY and world export; viewer also accepts Gaussian splats |
| Inspect orbital predictions or wind reports | [Instruments](instruments/README.md) — SGP4 and NOAA METAR plans |
| Explore documentary relationships alongside observations | [Maritime Observatory](maritime/README.md) — offline map, graph and temporal evidence |

## Build and investigate a world in one transaction

From the repository root with `holo` on PATH and a new session name:

```sh
holo -s baltic run --maritime maritime/data examples/baltic.json
holo -s baltic show --linked
holo -s baltic capture --linked baltic.png
holo -s baltic frames replay --times 1797805127,1797807000,1797808612
```

The [plan](examples/baltic.json) loads four public snapshots, traces a UK
designation to an OFAC interest record, repeats the query without registry
evidence, finds nearby observations, bins vessel locations and computes a
planar graph layout. Only the first query returns the two-hop path.
The nearest-neighbor results and voxel counts are separate analyses;
neither establishes a relationship. The voxel mesh is a snapshot at its
recorded time. Recompute it for another time using a new ID.

The example hides the inferred voxel mesh after computing it so it doesn't
cover the observations. Inspect `track-density` or use
`world.patch("track-density",{hidden:false})` to show it.

In Rune, press **L** to toggle linked views. They share selection and time.
Use **/** to search, **F** to center the selection, **I** to hide the inspector,
and **H** to toggle the chrome. **Connected** filters incoming and outgoing
records. The native globe uses [NASA Earth Observatory imagery](src/earth/README.md)
from July 2004. Credit NASA Earth Observatory when publishing captures.
Dense overviews sample markers and links; query the full session for counts.
`frames` uses one revision and one GPU device. Choose a new directory and
check `manifest.json` for timestamps and truncation flags. If rendering
fails, the directory can contain a partial sequence.

`holo run -` reads one plan. `--stream` reads one per line and stops on
the first failure; earlier commits survive. MCP `run` takes `{"plan":…}`.
Rust callers deserialize `operations::Plan` and call `operations::run`.
Use `create:true` only once, `expect` for optimistic concurrency and
`dry_run:true` to preview changes. Each step sees earlier edits; validation,
budget or revision failures discard the entire staged update.

`style`, `project` and `case` are also available as PsychoScript
`world.style`, `world.project` and `world.case`. For example:

```json
{"steps":[
  {"op":"style","input":{"preset":"paper","accent":"#ae4014","marker_scale":1.25}},
  {"op":"project","input":{"preset":"section","dimensions":2}},
  {"op":"view","input":"graph"}
]}
```

Use this on a session of earthquake points with longitude and `depth_km`.
The receipt gives axis units, domains and omitted counts. Only complete,
in-domain records get new graph coordinates. Others retain their previous
positions and can still be visible. Use a dedicated session for the population
being analyzed. Atlas positions are preserved. `holo describe case` details
how to cite, dispute and review records and check for missing or changed evidence.

```sh
echo '{"expect":0,"steps":[{"op":"path","input":{"from":"imo:9144782","max_hops":1}}]}' | holo -s baltic run -
holo describe run
holo describe nearby
```

PsychoScript exposes `world.path`, `world.nearby`, `world.terrain` and
`world.volume`. See [terrain](terrain/README.md) for a real Rainier grid
and [profiling](perf/README.md) for workloads and measurements. The CLI
alone reads `--maritime DIR`. Large datasets can be loaded once there and
queried over MCP using the same root and session. MCP limits requests and
successful `run` responses to 1 MiB each.

### Cross-check a second dataset

```sh
jq -s -f examples/port-distances.jq maritime/data/ports.json demo/seismic.rows.json |
  holo -s pacific run - > distances.json
jq '.results[1] | min_by(.nearest.distance_km)' distances.json
```

The [example](examples/port-distances.jq) indexes 3,806 ports, then searches
that index for the 65 magnitude 5+ epicenters in the bundled USGS window.
It adds all 928 earthquakes to the world and bins epicenters by location.
The closest pair is USGS `us6000uh6v` and Lae (`WPI-53230`), 24.34 km
apart on the sphere. The final step selects that event and measures the
pair independently. These distances describe geography only; impact
assessment would require additional evidence.

## Maritime Observatory

```sh
holo observe -o observatory.html
holo observe --from designation:RUS2187 --to company:56398
```

Explore a Baltic AIS sample alongside UK oil-carriage designations, US
Treasury relationships and worldwide ports. The same evidence index drives
agent queries and the offline page. Requires Node.js 20+ to compile.
[Run the local feed, inspect a path, and check provenance](maritime/README.md).

## Compose an interactive page

```sh
holo compose demo/seismic.compose.json --data demo/seismic.rows.json -o seismic.html
holo compose demo/harmonics.compose.json -o harmonics.html
```

Open either file offline. Track a USGS event across a globe, depth section,
timeline and daily coils, or animate a parametric curve. Each view is a
downloadable `.holo` program. See the [recipe guide](compose/README.md),
`holo describe compose` or the `compose` MCP tool.

## Run a portable program

```sh
cargo gc build --locked --release --bin holo
export PATH="$PWD/target/release:$PATH"
holo describe artifact
holo play demo/portrait.holo --inputs '{"speed":0.012}'
holo eval demo/orbit.holo --inspect --png orbit.png
holo eval demo/bloom.holo --png bloom.png
holo eval demo/resonance.holo --wav chord.wav --png chord.png
holo play demo/feedback.holo --inputs '{"speed":0.015}'
```

While `play` runs, edit `lobes` in `demo/feedback.holo` and save. The Rune host
validates each new program against the current time, inputs and projection. A
successful edit retains the named phase slot. An invalid edit leaves the prior
program running. This example advances once per rendered frame.

`eval` also accepts a program on stdin. It reports per-output statistics and
refuses to overwrite exports. The native curve adapter reads `x`, `y`, `z`
and evenly samples up to 16,384 vertices (`truncated` reports decimation).
An optional scalar `radius_px` (0.1–128) draws individual points instead of
joining samples. The browser ribbon also uses `x2`, `y2`, `z2`. Renderer settings live in the
host. The WAV adapter reads all `audio` samples as mono PCM16 at 48 kHz.

## Embed the engine

Depend on `holorune-core` at `engine/` for the standalone runtime. It requires
neither a graphics device nor a VM. The root package re-exports the core with
`default-features = false`. Feature `renderer` adds the native renderer; the
default `cli` adds Rune, Psychoscript, MCP and the executable.

```rust
use holorune_core::{Engine, Inputs};

fn example() -> Result<(), String> {
    let mut engine = Engine::default();
    engine.load_str(include_str!("demo/feedback.holo"))?;
    let inputs = Inputs::from([("speed".into(), 0.1)]);
    let frame = engine.step(0., &inputs)?;
    assert_eq!(frame["phase"], [0.]);
    let branch = engine.clone();
    assert_eq!(branch.state()["angle"], 0.1);
    Ok(())
}
```

See [program semantics and live editing](engine/README.md) and
[a minimal Rune host](examples/materialize.rs).

## Session demo

The existing session host offers a separate `holorune.world/1` scene model.
An agent edits that model in [Psychoscript](https://github.com/anomalyco/psychoscript).
A [Rune](https://github.com/anomalyco/rune) window follows each committed revision.

![Situation Room: synthetic relay delay between Nairobi and Dubai](demo/situation-room.png)

Rust 1.100 and a native GPU. Tested on Apple silicon with Metal. Use `cargo gc` in this workspace; plain Cargo works on machines without the build-cache wrapper.

```sh
holo demo
holo show
```

`demo` creates a new session and refuses to replace one. Run `holo show` directly to resume. `--session NAME` (default `default`) and `--root DIR` (default `.holorune` under the working directory) apply to every command. Use an absolute root when different clients share a room.

Meridian is a **synthetic network exercise** on 18 real city coordinates. The 184 ms event and all circuits are simulated. Atlas, Graph and Field are local projections in the viewer. Click a point or a row, drag to orbit, scroll to zoom, drag the timeline to seek, press Space to pause, arrows to step, R to reset the camera, Esc to deselect. `SYNCED` refers to the local session file. The viewer's clock and controls stay local.

## Billion-point atlas

```sh
holo -s billion demo --nodes 1000000000
holo -s billion show
holo -s billion cell 36.82 -1.29
holo -s billion locate 999999999
holo -s billion render globe.png --clean
```

Each simulated ID produces one longitude/latitude pair. `--seed` defaults to 42.
Workers build separate 2048 × 1024 histograms (8 MiB per worker, at most 16)
and merge them. One quarter of the distribution clusters around cities; the
rest uses the bundled Natural Earth land mask. This is a stress test, not
population data. `locate` regenerates one simulated position by zero-based ID.

The session stores a zlib-compressed grid of little-endian u32 counts. At
load time each group of four cells is summed to make the next resolution,
ending at 2 × 1. The GPU samples the 11-level pyramid on a sphere according
to each pixel's footprint. The layer is anchored at the origin, radius 1.
Click the globe to inspect a finest-level cell. Interactive objects take
precedence over the map. `world.cell(lon,lat)` returns the same count and
cell bounds to Psychoscript. Density is visible in Atlas only.

For external positions, use a fresh session and a headerless UTF-8 `lon,lat`
file, one pair per line, or stream packed little-endian float32 pairs:

```sh
holo -s sensors density positions.csv --source "weather stations"
holo -s exercise density --binary --source "generator" --status simulated < points.bin
```

Longitudes range from −180 to 180, latitudes from −90 to 90. Each layer
supports 1 through 4,294,967,295 points. Imported layers retain counts,
not the input records, attributes, identities or edges. Keep raw data for
other queries. Ordinary editable entities, such as routes and track markers,
remain subject to the separate budgets below.

## Agent loop

In a second shell in the same directory, with `holo` on PATH:

```sh
holo describe script
holo script demo/check.js
holo snapshot baseline
holo script --dry-run demo/graph.js
holo script demo/graph.js
holo inspect
holo diff baseline
holo render graph.png --width 1600 --height 900
holo script demo/field.js
holo capture field-room.png
holo restore baseline
```

`render` draws the scene and label overlay. `capture` runs the entire Rune application headlessly. Both use the saved world; `render --time 3` samples without committing. Pick a new output path. `inspect` reports projected anchors, estimated label collisions, render limits, link and provenance diagnostics. An anchor inside the viewport does not guarantee an object is unobscured.

Write a program on stdin or supply a file. Host reads return copies. Staged writes become visible together at commit. An uncaught error, invalid world, or stale revision rejects the edit. A read-only script preserves undo. `restore previous` swaps back one generation; named snapshots survive further edits. Saving the same snapshot key replaces it.

```sh
holo script - <<'JS'
const route = world.get("route.nbo.dxb")
world.patch("alert", {color:"#ff8756", label:`SIM / ${route.data.latency_ms} ms`})
world.select("alert")
return world.measure("city.nbo", "city.dxb")
JS
holo branch alternate --from baseline
holo query '{"status":"simulated","kind":"path"}'
holo export > world.json
holo -s replay import world.json
```

`holo guide` is the machine-readable reference. `holo search particles`, `holo describe motion`, `holo describe charts` and `holo describe feed` narrow it. Inspect `result`, `diff`, `committed` and `revision` in script receipts. CLI errors go to stderr as JSON after argument parsing.

### MCP

Start `holo --root /absolute/session/directory --session default mcp` as a local stdio server. `materialize` accepts an inline `.holo` program, scalar inputs, time and an optional PNG preview without touching a session. Session tools are `guide`, `script`, `read`, `query`, `inspect`, `diff`, `snapshot`, `restore`, `preview`. The last returns an inline PNG. No network listener or filesystem tool is exposed to scripts.

### More worlds

```sh
holo -s assembly open
holo -s assembly script demo/assembly.js
holo -s assembly show
```

| Program | What to look for |
|---|---|
| `demo/assembly.js` | 100,000 stable particle IDs morph between a shell and a helix. Compare seconds 1, 3.5, 6. |
| `demo/vortex.js` | GPU spiral and figure-eight particle motion |
| `demo/morph.js` | Mesh reconstruction and camera keyframes |
| `demo/charts.js` | Sparkline, 3D histogram and vector field |
| `demo/investigation.js` | Focused investigation after `holo demo` |
| [Earth](demo/earth/README.md) | NOAA weather observations and predicted ISS/Tiangong tracks from CelesTrak elements |
| `demo/ncsx.js` | BRepGPU's NCSX goal object: 18 modular-coil envelopes and the FOCUS plasma boundary from SIMSOPT Fourier coefficients |

```sh
holo -s ncsx open
holo -s ncsx script demo/ncsx.js
holo -s ncsx render ncsx.png --clean --width 1600 --height 1000
```

The NCSX study embeds the pinned `NCSX.dat` coil centerlines (30 modes, three
base coils) and `input.NCSX_c09r00_halfTeslaTF` plasma boundary modes (136
modes) from SIMSOPT commit
`81436b4f7c655a4099eadadb168b7cc27923e555`. Three field periods and
stellarator symmetry give 18 coils. Coil-pack sections are illustrative
rectangles and the plasma boundary is not the vacuum vessel. `site/ncsx.js`
builds the same mesh client-side for an interactive WebGL2 viewer on the
public site.

Use separate sessions for independent scenes. `layout --steps 48` computes a deterministic 3D force layout, preserving atlas coordinates; add `--planar` for XY. `measure A B` reports atlas center distances and great-circle metrics for globe use. `slice x -0.4 0.4` clips visible triangle meshes and hides outside nodes; `explode 1.5` separates parts. Snapshot before editing geometry.

## Live data and Blender

```sh
holo -s earth open
holo -s earth script demo/earth/weather.js
holo -s earth ingest demo/quakes.geojson
holo -s earth watch --once
```

`ingest` accepts GeoJSON Points and LineStrings or telemetry. `stream` reads one JSON batch per line and commits each independently. It stops at a bad batch, retaining earlier commits. For example:

```json
{"source":"exercise","status":"simulated","tracks":{"probe":[[0,0,0,1],[10,1,0,0]]}}
```

Coordinates are Y-up; a unit globe faces +Z at 0° longitude, 0° latitude. Track samples are `[seconds,x,y,z]` relative to the entity position. The script controls the time origin. Data sources should use consistent units and explicitly mark predictions and simulated records. The included observations are snapshots.

For a running local [Baku](https://github.com/anomalyco/baku) session `studio`, create a separate HoloRune session for the assembly:

```sh
holo -s model open
holo -s model baku studio
ba session watch studio --format binary | holo -s model baku studio --stream
```

The bridge follows evaluated visible triangles, transforms, base colors and removals. A reconnect needs a fresh full snapshot. Baku owns its scene; a refresh replaces the imported meshes. Cameras, lights, materials beyond base color and wire-only objects stay in Blender.

## Embed and verify

[`examples/embed.rs`](examples/embed.rs) places two independent GPU views inside a Rune layout. Use `canvas::viewport(mark)` with a unique mark and install `canvas::Canvas` on the Rune app. The callback receives app state, mark and pixel size. Return `scene::build` for each viewport. `Canvas::render_with` lets other effects share the compositor.

```sh
cargo gc run --locked --example embed
cargo gc fmt --all -- --check
cargo gc clippy --locked --workspace --all-targets -- -D warnings
cargo gc test --release --locked --workspace -- --include-ignored
cargo gc test --locked --no-default-features
cargo gc test --locked --no-default-features --features renderer
HOLO=./target/debug/holo node compat/parity.mjs
node --test compat/parity.test.mjs
uv run --offline demo/earth/refresh.py --check
```

Ignored tests exercise a GPU and regeneration of a billion simulated points. The last check needs cached `sgp4`. See [compatibility checks](compat/README.md) and the [integration ledger](ROADMAP.md). Validation is local.

## Public briefing

`site/` is a single page with two interactive studies: the live
`portrait.holo` graph diff and the NCSX stellarator mesh viewer.
Run `sh web/build.sh` with `wasm32-unknown-unknown` and wasm-bindgen CLI
0.2.130 and Node 24 to regenerate the browser module, bindings, gallery
sources, `portrait.holo` and `resonance.holo`.
After a native release build use `node web/parity.mjs` (Node 24) to compare
the two runtimes, then serve `site/` over HTTP for browser testing.

`node web/flights.mjs` checks the daily schedule, wraparound, replay/live
handoff, gallery source fidelity and Wasm frame timings including output
transfer. `site/flights.js` builds a `.holo` graph for 1,356 fictional
departures. Both clocks supply UTC seconds to the same `sample(seconds)`
interface. Its `lon`, `lat`, `active` and `progress` columns use stable
schedule order. Only airborne rows have meaningful positions and progress.
The schedule and renderer stay outside the runtime. A different evaluator
can implement `load`, `frame` and `exportText`; validate it against the
same samples before switching. There is no Blood runtime dependency.

`wrangler.jsonc` serves only `site/` on the Cloudflare custom domain. Verify
changes locally before a manual `bunx wrangler deploy`. GitHub Actions are
disabled. Never place private data or session files in `site/`. `atlas.bin`
retains the simulated count grid from the one-billion-point demo with seed 42
for the density test. `cargo gc test --release --locked briefing_grid -- --ignored`
regenerates the points and compares the full count grid with that asset.

## Operating limits

- Sessions store current and previous worlds together, with a file lock and atomic replacement. Use a trusted local directory; session JSON and PNGs are plaintext. Do not expose the process as a public service.
- The Rust Psychoscript VM has no ambient I/O. Programs have a 256 KiB source cap, 2 million steps, a 3 s VM timeout, 64 MiB VM heap and 16 MiB cumulative host argument budget. Native calls, serialization and GPU work have separate costs.
- A world is limited to 31 MiB of serialized interchange data, 100,000 entities and 500,000 geometry entries plus links combined. CPU projection budgets 16,384 anchors and 160,000 triangles. GPU compute adds up to 131,072 particles across 64 clouds. Check `viewport.truncated` before interpreting a dense visualization.
- Native wgpu depth-tests opaque geometry and composites transparent triangles back to front. Intersecting transparent surfaces can still sort incorrectly. The first globe uses a textured analytic sphere; additional globes use the legacy geometry path. Most native geometry is CPU-projected. Bloom and decorative flow are optional. The separate Canvas, WebGL and Rune hosts have their own display controls.
- Treat scripts as trusted local code. The host budget applies after argument materialization; [PsychoScript #433](https://github.com/anomalyco/psychoscript/issues/433) describes a memory limit gap. Isolate untrusted processes externally.
