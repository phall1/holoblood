# Native world profile

From the repository root, with a working headless wgpu adapter:

```sh
cargo gc run --locked --release -p holorune --no-default-features --features renderer --example profile_world
```

The example prints JSON to stdout. Use the same machine, power mode, renderer
features and input files for comparisons. Run several times on an idle host.
The example embeds the checked-in data at compile time; it makes no feed
requests and leaves saved sessions alone.

## Reference run

Apple M4 Pro (20 GPU cores), macOS 27.0.1, rustc 1.100.0, wgpu 30.0.2,
1280 × 720, 2026-12-20. One run, milliseconds **p50 / p95**:

| Operation | Atlas | Registry graph |
| --- | ---: | ---: |
| CPU projection and scene build | 6.12 / 6.42 | 4.13 / 4.52 |
| Headless render of built scene | 17.06 / 22.08 | 16.88 / 22.85 |
| Full frame through RGBA readback | 25.01 / 25.77 | 23.12 / 25.99 |
| Seek through CPU scene build | 5.82 / 6.33 | — |
| Seek through RGBA readback | 25.65 / 29.71 | — |
| Force layout, eight steps | — | 54.28 / 62.25 |
| JSON snapshot encode | 1.16 / 1.24 | 0.72 / 1.11 |
| JSON snapshot decode | 2.25 / 2.32 | 1.49 / 1.58 |

| Fixed scene | Atlas | Registry graph |
| --- | ---: | ---: |
| Projected points | 4,052 | 1,999 |
| Triangles | 81,202 | 45,792 |
| Snapshot bytes | 1,476,943 | 773,730 |
| Metal baseline bytes | 737,280 | 737,280 |
| Metal sampled peak bytes | 64,405,504 | 57,229,312 |
| Metal samples | 134 | 139 |

Two subsequent runs reproduced both scene counts, snapshot sizes and sampled
Metal peaks. Atlas full-frame p50 varied from 25.01 to 39.56 ms across the
three runs, with p95 as high as 133.96 ms. Treat these as observations on
a shared machine; a single run is too noisy for a regression threshold.

The largest single cost was recomputing the graph layout. Eight steps visit
15,976,008 unordered pairs for just 1,453 edges. Keep layout off the frame
path. For fixed scenes, headless rendering took longer than projection in
both cases. Device setup and synchronous readback are included, so compare
against a persistent device before attributing that time to GPU drawing.
JSON conversion cost less than projection here. These timings say little
about storage latency or sustained interactive frame rate.

## Reuse and large layouts

`reused_render`, `reused_frame` and `reused_seek_to_frame` keep one
`gpu::Headless` per workload. The harness checks pixel equality against
the fresh-device output before timing. A separate 21-frame comparison
on the same machine measured median GPU submission through readback
including fresh setup vs reuse: atlas 13.48 vs 4.54 ms, registry 8.81
vs 4.67 ms. These measurements exclude CPU projection and PNG encoding.
In a subsequent run of this harness including projection and readback,
median frame times were 19.67 vs 9.08 ms on the atlas and 22.20 vs
7.20 ms on the registry. The reused atlas seek-to-frame median was
8.06 ms. These are headless measurements; interactive Rune adds UI work.

```sh
cargo gc test --locked --release -p holorune --lib analysis::layout::tests::maritime_default_layout -- --ignored --nocapture
```

The full 7,009-member import took 68–73 ms for 48 steps in four consecutive
release runs with identical positions; a busy machine took 138–462 ms.
Above the exact work cap, graphs with at least 2,000 members sample
repulsion deterministically and still evaluate every link and step.
Graph positions are display coordinates. Only declared links are evidence.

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
  static. `analysis::layout` starts from sorted IDs each time; its output
  must reproduce the initial laid-out snapshot byte for byte.
- Each operation discards a warm-up and times 21 calls with `Instant`.
  The table reports the 11th and 20th sorted durations. Returned values
  are dropped after timing. Measurements are independent; medians need
  not add up. Compare counts before comparing timings.
- `scene::build` includes track evaluation, projection, tessellation, label
  preparation and depth sort. `gpu::render` creates a device and painter,
  draws, waits and reads back RGBA. Full frame calls both. No UI, label
  compositing or PNG encoding. The example checks validation, snapshot
  round-trip, nonempty untruncated fixed scenes and nonuniform readback.
  JSON timings use compact `World` bytes in memory, excluding validation,
  locking and disk operations.
- On macOS a separate render of the same built scene runs while the main
  thread reads `MTLDevice.currentAllocatedSize` on the system default GPU,
  sleeping 100 µs between samples. The peak includes baseline allocations
  and can miss short spikes. This measures Metal allocations in the process,
  including shared resources, rather than physical residency. Use a single
  GPU host where wgpu picks the default Metal device. No detected increase
  or missing device yields `null`; other platforms omit the Metal field.

Reference SHA-256 values under `maritime/data/`:

```text
f188f17edf51d15be8e3cf840c5981e8a841cbbaea68bc7aa34414b449b0c87d  ports.json
a881e27f306f03d041186d005618fa8867c0487f9a683d3e8884b04bcc13f38b  ais.json
0ad5e58d0791c8363ce5c41ee8dd49ed9721c121768773f9bac20d58cc4e9493  registry.json
```
