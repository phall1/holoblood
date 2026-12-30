# HoloBlood

A two-minute film that nobody filmed. Your machine draws it live, in one continuous shot, from a program
written in [Blood](https://github.com/anomalyco/blood).

**[Watch it at holoblood.phall.io](https://holoblood.phall.io).** Drag to look around. Space holds it.

[![A frame of the take](site/shot/still.png)](https://holoblood.phall.io)

It starts on an 11 mm bearing ball and pulls back: an engine, an aircraft, the factory ship that builds it,
sunrise over the Earth. It laps the world, drops into a server, and follows one request through the MAREA
cable on the sea floor to Spain. The reply comes back by laser between satellites, with the camera close to the speed of
light beside it. Then out past GPS, the geostationary ring and the Moon, and
back into the ball.

It loads no models, images or footage. The geometry, motion, camera, lettering and shaders are in
[packages/shot](packages/shot), which compiles to one WebAssembly file. A small script,
[shot.js](site/shot/shot.js), hands its bytes to WebGL2.

This repository also holds [`holo`](#the-desktop-tools), a set of Mac tools that let an agent make
smaller worlds.

## Build and run the film

On Linux or macOS, with [Blood](https://github.com/anomalyco/blood#readme), Git, Clang and `wasm-ld`:

```sh
./deps.sh                    # once: stages pinned sources in pkg/
blood pkg fetch
blood test packages/shot
packages/shot/build.sh       # writes site/shot/shot.wasm
python3 -m http.server 8000 --directory site
```

Open <http://localhost:8000>. Add `?t=32` to hold the film at second 32. `workspace.blood` pins the
compiler, and Blood downloads that version by itself.

## How the film works

**One world, in metres.** The ball, the ship and the Earth share one space, at their own sizes, in `f64`.
Each frame, every part is placed relative to the camera first and narrowed to `f32` after that. What is
close to the camera stays sharp wherever in the world it is. See [space.blood](packages/shot/space.blood).

**Depth by doublings.** An ordinary depth buffer can't hold a gear and a planet. The shaders write the
logarithm of the distance instead, so each doubling gets an equal share of the buffer. It has room for 46.

**Parts that assemble themselves.** A part is a run of lines and faces with a few numbers: when it
appears, how far from home, and when it flies in. The camera is a table too: what to look at, from how
far and from which angle. See [forge.blood](packages/shot/forge.blood) and
[film.blood](packages/shot/film.blood).

**A frame is a function of time.** Give the film a second and a screen size and it lays out that frame.
It remembers nothing from the frame before, except how far you have dragged the view. That is why `?t=`
works, and why a test can check that the last picture is the first one.

**The liquid is simulated.** The coolant round the chip is 5,476 particles that push each other apart, stepped
60 times a second, with ripples and spray on top. It does have a past, so a jump replays it from the start of
the scene or the nearest saved half second. Played or jumped to, a moment looks the same to the last bit,
unless you stir the tank by dragging. See [liquid.blood](packages/shot/liquid.blood).

**It carries its own shaders.** They are GLSL text inside the Blood program
([shaders.blood](packages/shot/shaders.blood)). The page asks for them and WebGL2 compiles them.

### What is true

- **Orbits.** Each satellite's speed comes from its height and the Earth's gravity. The lowest take about
  95 minutes to go round. The geostationary ring keeps pace with the ground.
- **Satellites.** There are 4,408, in the five shells the FCC authorised for Starlink in 2021, at those
  heights and tilts. GPS and the geostationary ring are at their real heights too.
- **Near light speed.** The camera reaches 0.99 of the speed of light. Where things appear, and how far
  their light shifts, follow the exact aberration and Doppler formulas for a scene at rest.
- **The race.** The cable is 6,605 km of glass with an index of 1.468, so the request needs 32.3 ms. The
  reply takes the shortest path the lasers offer, in vacuum. A test checks that it is faster, counting the
  way up and down.

### What is invented

- The aircraft, the ship, the submarine and the server hall. None of them exists.
- The Moon's craters, all but one. Its size and distance are real.
- The ending. For the Earth to become the ball, the bearing around it is drawn as large as that takes.
- How the orbital planes are phased against each other, and so the exact path of the reply.
- The pace. Orbits run 18 times too fast, later 600 times, and stop while the reply is in flight. The
  ride beside it is slowed from milliseconds to seconds.
- The light in the fibre. It is drawn as a ray bouncing at a shallow angle; a real fibre this thin guides a
  single wave.
- The colours. The Doppler shift picks blue or red, but the change in brightness is toned down, or you
  would see nothing else.
- The cable's route. It is drawn as the shortest line; the real one wanders. The timing uses the real length.

The formulas are in [sky.blood](packages/shot/sky.blood), and
[shot_tests.blood](packages/shot/shot_tests.blood) checks them.

## The desktop tools

Ask an agent for a world, an animation or a data view. It writes one file. `holo` draws
with Metal, so it needs macOS on Apple silicon.

```sh
./deps.sh
blood build holo.main --release -o build/holo
export PATH="$PWD/build:$PATH"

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

Worlds hold meshes, paths, terrain, voxel volumes, particles, charts, graphs and a globe, with keyframes
on one timeline. Any object can carry a source, a confidence and a status.

- `holo guide` is the full reference, made for agents. `holo search particles` narrows it down.
- `holo --root /absolute/folder mcp` is a local MCP server with the same abilities. It opens no network port.
- `holo ingest demo/quakes.geojson` reads GeoJSON or telemetry. `holo density` counts lon,lat rows into a globe.
- `holo play demo/feedback.holo` runs a [`.holo` program](packages/engine/README.md), a small numeric
  file, and reloads it when you save.
- `holo term demo/feedback.holo --inputs '{"speed":0.015}'` plays one inside a terminal that speaks
  Kitty graphics (Ghostty, Kitty, WezTerm, a phux pane). A JSON object per line on piped standard
  input sets its inputs: [integrations/phux](integrations/phux) draws your agents as a live galaxy.
- `phux creator run -- holo tile demo/orbit.holo` shows one as a tile of phux 2.0, which a drag orbits and
  the wheel zooms.
- `holo -s baltic run --maritime maritime/data examples/baltic.json` joins ships, sanctions, companies and
  ports from [public records](maritime/README.md), all at once or not at all.

Sessions live in `.holoblood/` under the current folder; `--root DIR` and `-s NAME` choose others.
More scripts to start from are in [demo/](demo).

### Play a world in a page

The [player](player/README.md) plays meshes and paths only. It refuses globes, particles, charts and
`.holo` programs with a message. Host `player/web/` as `player/`, put the world file in it, and embed it:

```html
<iframe src="player/?src=becoming.json"></iframe>
```

## Limits

- The film needs a browser with WebGL2.
- Scripts are for code you trust. They stop after 10 seconds, 1 billion steps or 64 MiB, but the
  script engine is young. Isolate anything hostile.
- A world holds up to 100,000 objects and 31 MiB. A picture draws up to 160,000 triangles and 131,072
  particles; `inspect` reports when something was cut.
- Sessions are plain files for one person's machine, not a service.
- Simulated, predicted and inferred data stays marked as such. Keep it that way in what you publish.

## Work on it

```sh
blood check && blood lint packages && blood test packages   # packages/acceptance runs build/holo: build it first
packages/player/build.sh && site/build.sh                   # the browser player, then the site's world files
```

The second line needs Binaryen and a built `holo`. A push to `main` publishes the committed `site/` as it is.

`tools/update-blood` moves to the newest Blood release and script engine, then runs the checks.
[ROADMAP.md](ROADMAP.md) says what comes next. Files and sessions from when this was HoloRune still
open. Its last Rust version is the tag `rust-final`.

## Credits

Earth imagery in the desktop tools: NASA Earth Observatory,
[Blue Marble: Next Generation](packages/gpu/earth/README.md). Fonts: Noto Sans in the tools, under the
[SIL Open Font License](packages/font/OFL.txt); Anton and Commit Mono on the site, under
[the same licence](site/fonts/NOTICE).
