# Native world profile

From the repository root, on a Mac with a GPU:

```sh
blood build profile.main --release -o build/profile && ./build/profile
```

It prints JSON to stdout, reads only `maritime/data` and leaves saved sessions alone. Compare runs
on the same machine and power mode, several times, when it is idle.

## Reference run

Apple M4 Pro (20 GPU cores), macOS 27.0, 1280 × 720, 2026-12-22. Blood 0.0.19 (Metal) against the
last Rust build (`f538ba3`, wgpu 30.0.2), three runs of each taking turns on a **busy** machine (load
above 70); the run with the middle p50, milliseconds **p50 / p95**:

| Operation | Atlas, Blood | Atlas, Rust | Registry, Blood | Registry, Rust |
| --- | ---: | ---: | ---: | ---: |
| CPU projection and scene build | 2.13 / 3.65 | 4.09 / 5.05 | 1.41 / 15.16 | 2.28 / 4.06 |
| Headless render of built scene | 6.16 / 28.80 | 17.31 / 33.67 | 4.78 / 23.39 | 16.01 / 23.92 |
| The same, one device kept | 1.51 / 3.28 | 3.41 / 17.24 | 0.93 / 2.56 | 1.49 / 3.30 |
| Full frame through RGBA readback | 8.73 / 19.81 | 22.53 / 62.23 | 8.35 / 10.90 | 20.20 / 24.15 |
| The same, one device kept | 4.35 / 14.69 | 11.48 / 25.44 | 2.89 / 7.37 | 4.54 / 9.39 |
| Force layout, eight steps | — | — | 61.11 / 67.31 | 127.67 / 160.86 |
| JSON snapshot encode | 3.16 / 3.77 | 1.29 / 2.76 | 1.80 / 7.27 | 0.70 / 0.73 |
| JSON snapshot decode | 6.86 / 40.03 | 2.38 / 2.87 | 3.94 / 4.97 | 1.45 / 1.46 |

Both draw the same scenes: 4,052 points and 48,786 triangles in the atlas, 1,999 and 26,894 in the
registry graph, from snapshots of 1,476,943 and 773,730 bytes. With load this high, p95 says more
about the machine than about either build.

Keep layout off the frame path: eight steps visit 15,976,008 unordered pairs for 1,453 edges. Above
the exact work cap, graphs with at least 2,000 members sample repulsion deterministically and still
evaluate every link and step. Graph positions are display coordinates. Only declared links are evidence.

## What is measured

- **Atlas:** all 3,806 NGA World Port Index entries and 966 Fintraffic /
  [Digitraffic](https://www.digitraffic.fi/en/marine-traffic/) AIS reports
  ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)) grouped into
  246 MMSI tracks. Longitude and latitude become unit-sphere coordinates;
  timestamps stay in seconds. Markers and tracks only, with no opaque globe.
  Fixed frames use the last timestamp. Both seek passes set `World.time`
  at the same 21 evenly spaced instants from 1797805127 to 1797808612,
  visiting index `11*i mod 21`. Visibility can vary before a first fix.
- **Graph:** all 1,453 US Treasury OFAC vessel-to-company relationships,
  deduplicating nodes by IMO (1,427) and company ID (572). The graph is
  static. `analysis.layout` starts from sorted IDs each time; its output
  must reproduce the initial laid-out snapshot byte for byte.
- Each operation discards a warm-up and times 21 calls.
  The table reports the 11th and 20th sorted durations. Returned values
  are dropped after timing. Measurements are independent; medians need
  not add up. Compare counts before comparing timings.
- `scene.build` includes track evaluation, projection, tessellation, label
  preparation and depth sort. A headless render creates a device and painter,
  draws, waits and reads back RGBA. Full frame calls both. No UI, label
  compositing or PNG encoding. The profile checks validation, snapshot
  round-trip, nonempty untruncated fixed scenes and nonuniform readback.
  JSON timings use compact `World` bytes in memory, excluding validation,
  locking and disk operations.
- `metal` gives `MTLDevice.currentAllocatedSize` before drawing and with one device's buffers and
  textures held: allocations of the process, not physical residency.

Reference SHA-256 values under `maritime/data/`:

```text
f188f17edf51d15be8e3cf840c5981e8a841cbbaea68bc7aa34414b449b0c87d  ports.json
a881e27f306f03d041186d005618fa8867c0487f9a683d3e8884b04bcc13f38b  ais.json
0ad5e58d0791c8363ce5c41ee8dd49ed9721c121768773f9bac20d58cc4e9493  registry.json
```
