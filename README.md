# HoloBlood

Ask an agent for a world, an animation or a data view. It writes one file, and that file plays anywhere.

[holoblood.phall.io](https://holoblood.phall.io) · written in [Blood](https://github.com/anomalyco/blood)

![Situation Room: synthetic relay delay between Nairobi and Dubai](demo/situation-room.png)

## Build

The desktop tools draw with Metal, so they need macOS on Apple silicon. Blood needs LLVM and lld 22.

```sh
./deps.sh                                          # once: stages the pinned script engine in pkg/
blood build holo.main --release -o build/holo
export PATH="$PWD/build:$PATH"
```

`workspace.blood` pins the compiler, and Blood downloads that version by itself.

## Make a world

```sh
holo open
holo script demo/becoming.js     # or - to read a script from standard input
holo show                        # a window that follows every change
holo render frame.png --time 8
holo export > becoming.json      # the file: play it, send it, keep it
```

A script is a small JavaScript program with a `world` to change. It has no files, network or clock.
HoloBlood runs it on a copy, checks the result and commits it, or changes nothing:

```sh
holo script - <<'JS'
world.put("drop", {kind: "mesh", color: "#d3122a", status: "simulated",
  data: {points: [[0, 1, 0], [-1, -1, 0], [1, -1, 0]]}})
world.select("drop")
JS
holo inspect            # what is on screen, and what is hidden, cut off or lacks a source
holo snapshot good      # then `holo diff good`, `holo restore good`
```

`holo guide` is the full reference, made for agents. `holo search particles` and
`holo describe motion` narrow it down. Errors are JSON on standard error; a mistyped command gets
plain usage text.

Sessions live in `.holoblood/` under the current folder; `--root DIR` and `-s NAME` choose others.

### From an agent

`holo --root /absolute/folder mcp` is a local MCP server with the same abilities: scripts, queries,
pictures, snapshots and plans. It opens no network port, and scripts can't reach your files.

## Play it in a page

The [player](player/README.md) is one small module. Today it plays meshes and paths; globes, particles,
charts and `.holo` programs are being added. Host `player/web/` once:

```html
<iframe src="player/?src=becoming.json"></iframe>
```

## What fits in a file

| | |
|---|---|
| Geometry | meshes, paths, surfaces, terrain, voxel volumes, up to 131,072 GPU particles |
| Motion | keyframes for position, size, colour, shape and camera on one timeline |
| Geography | globe with NASA imagery, tracks over time, up to 4.3 billion counted points |
| Data | charts, projections of any records, force-directed graphs, live streams |
| Evidence | sources, confidence and status on every object |

A `.holo` file is smaller still: a numeric program that computes curves, points or sound from time and
a few inputs. See [its format](packages/engine/README.md).

```sh
holo play demo/feedback.holo --inputs '{"speed":0.015}'     # edit the file while it runs
holo eval demo/resonance.holo --wav chord.wav --png chord.png
```

## Bring in data

```sh
holo ingest demo/quakes.geojson                 # GeoJSON or telemetry; `holo stream` reads one batch a line
holo density points.csv --source "stations"     # lon,lat rows, counted into a globe
holo -s baltic run --maritime maritime/data examples/baltic.json
holo baku studio                                # geometry from a running Baku session
```

[examples/baltic.json](examples/baltic.json) is a plan: several steps that commit together or not at
all. It joins ships, sanctions, companies and ports from [public records](maritime/README.md).

## The take

The [site](https://holoblood.phall.io) opens on one continuous shot, from an 11 mm bearing ball through an
engine, an aircraft, a ship and low Earth orbit, back into the ball. [packages/shot](packages/shot) is all of
it: geometry, flight, camera, lettering and shaders, in Blood, as one WebAssembly file. The page hands its
bytes to WebGL2. It is a program, not a `holoblood.world/1` file, and it builds on Linux too:

```sh
blood test packages/shot && packages/shot/build.sh      # writes site/shot/shot.wasm
```

## Demos

| Script | |
|---|---|
| [becoming.js](demo/becoming.js) | This project's old name turning into its new one |
| [room.js](demo/room.js) | A simulated outage between 18 cities. `holo demo` opens it |
| [assembly.js](demo/assembly.js) | 100,000 particles from a shell to a helix |
| [ncsx.js](demo/ncsx.js) | Stellarator coils and plasma edge from published SIMSOPT data |
| [bubble-sort.js](demo/bubble-sort.js), [bridge.js](demo/bridge.js), [morph.js](demo/morph.js) | Moving meshes and cameras |
| [charts.js](demo/charts.js), [weather.js](demo/earth/weather.js) | Data in space |

`holo -s billion demo --nodes 1000000000` counts a billion simulated points into a globe.

## Limits

- Scripts are for code you trust. They stop after 10 seconds, 1 billion steps or 64 MiB, but the
  script engine is young. Isolate anything hostile.
- A world holds up to 100,000 objects and 31 MiB. A picture draws up to 160,000 triangles; `inspect`
  reports when something was cut.
- Sessions are plain files for one person's machine, not a service.
- Simulated, predicted and inferred data stays marked as such. Keep it that way in what you publish.

## Work on it

```sh
blood check && blood lint && blood test packages   # packages/acceptance runs build/holo: build it first
packages/player/build.sh && site/build.sh       # the browser player, then the site's demo files
```

`tools/update-blood` moves to the newest Blood release and script engine, then runs the checks.
[ROADMAP.md](ROADMAP.md) says what comes next. Files and sessions from when this was HoloRune still
open. Its last Rust version is the tag `rust-final`.

Earth imagery: NASA Earth Observatory, [Blue Marble: Next Generation](packages/gpu/earth/README.md).
Font: Noto Sans, under the [SIL Open Font License](packages/font/OFL.txt).
