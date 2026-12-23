# Integration ledger

Keep GitHub Actions disabled. Run checks locally. The script contract and
`holorune.world/1` interchange are the compatibility boundary.

## Spatial and visual workspaces · 2026-12-21

The native scene, embedded canvas and headless output share the depth-tested
wgpu painter and world style. Earth and compute particles run on the GPU.
Static PBR mesh inspection uses Studio's WebGL renderer. Atlas handles tiled
cartography; external providers require explicit opt-in. Composition and
Maritime Observatory remain independent offline browser hosts.

Reproduce the image-to-case path with `node compare/check.cjs target/release/holo`
using the same Playwright setup as `compose/check.cjs`. Run each adapter's
checks in its own pinned environment. The [workspace index](README.md#choose-a-workspace)
links datasets, licenses and model limitations. These individual checks do
not establish open-world location accuracy, image authenticity or a product
quality comparison with another service.

Keep one Cargo validation owner. Finish module and manifest edits before
starting a full release run: a single invocation can compile binaries and
later run rustdoc against different source states.

Upstream recheck: [Rune `550ca642`](https://github.com/anomalyco/rune/commit/550ca642919196201365062962d9fa8fbc84b3e0)
still exposes `rune_gpu` through its compositor. Keep the compatible pin.
Baku v0.7.5 and dev use the same scene-delta watch protocol. PsychoScript
[dev #432](https://github.com/anomalyco/psychoscript/pull/432) requires Blood
0.0.17; the pinned revision uses 0.0.14. Neither a public compiler nor access
to the private regex dependency was available during this check.

## Stack: Rust, with the file as the contract · 2026-12-22

The question was which stack to build on if Blood (v0.0.19, public) matures.
The same browser player was built three times: from the wgpu renderer, as a
small Blood module, and as that small design in Rust. Median of interleaved
runs on a busy Apple silicon Mac:

| | Rust, small | Blood, small | Rust, wgpu renderer |
|---|---:|---:|---:|
| Wasm, gzip | 52 KB | 107 KB | 920 KB |
| Frame, 100k triangles (Node) | 1.9 ms | 3.1 ms | not measured |
| Open, 12 MB file (Node) | 28 ms | 64 ms | not measured |

These are both small designs' speed builds. In size builds they are 47 and 97 KB.
Three quarters of the wgpu build is its WebGL2 fallback. Edit loops tied.
[player/](player/README.md) is the small Rust design with fixes on top.

- **Blood's design advantages are real:** declared effects, cached test
  verdicts, strict derived JSON, no `unsafe` at the wasm boundary, and
  identical math on every target. None needs a rewrite here to be useful.
- **Reconsider** if one Blood codebase can draw textured Earth, density and
  particles natively and on the web, or if its wasm overtakes this player.
- **Engine finding:** specialised loops and reused buffers ran the numeric
  core 3 to 20 times faster in Rust. The prototype is
  on branch `engine-tuned`; it changes the engine's API and isn't merged. Its
  native and wasm math also differ in the last bits; the `libm` crate made
  them identical, at some cost to native trigonometry.

The [Blood PsychoScript VM](https://github.com/anomalyco/psychoscript/tree/dev/blood)
is a separate choice. Run [`compat/`](compat/README.md) against both VMs
before adding it behind a Cargo feature.

## Native dependencies

Verified Rune `04ef0834` with release snapshot tooling and the matching
text/window patches. Newer `f9530e70` uses `rune_gpu`; moving beyond this
pin requires porting the compositor and rechecking native captures.
PsychoScript `b753e798` passes the HoloRune contract. See `compat/` for
the upstream debug stack limit. Baku 0.7.5 snapshot and delta imports
agreed after seven packets; skipping a revision rejected the update.

Rune and Psychoscript track explicit upstream commits in Cargo.toml. For
each bump, run the local test suite, headless render and live viewer checks.
For Baku updates, check both snapshot and delta streaming against a disposable
scene before changing the decoder. Keep private sessions and credentials
out of fixtures and commits.

When validating parallel changes, assign one owner to Cargo per target
directory. Start with the pins and feature set settled, run the combined
workspace suite, then Clippy. Simultaneous per-module builds queued behind
the same lock and repeated Rune builds during this integration. Browser,
Python and data checks can run alongside compilation.

## Local engine delivery

- [Transactional plans](examples/baltic.json) share one native API across
  Rust, CLI and MCP. The checked-in maritime inputs produce 7,009 entities,
  2,671 documentary edges and 966 fixes. Native traversal distinguishes
  effective and retrieval times. Spherical searches return source metadata.
- [Measurements](perf/README.md) cover projection, seek, frame, layout,
  snapshot and sampled Metal allocation. CPU projection and JSON sessions
  remain in place. Large layouts use deterministic sampled repulsion once
  exact work exceeds budget. Headless sequences reuse GPU resources.
- Linked Rune views share selection and playback. [Visibility tests](tests/visibility.rs)
  cover horizon clipping, missing measurements and uncertainty. Terrain uses
  [bounded grids](terrain/README.md); sparse volume meshes retain bin membership.
  Occlusion uses spheres, with conservative omissions for intersecting fills.
- [Operator exports and live feeds](maritime/README.md) cover POSIX identity,
  source grants, expiry, authenticated audit receipts, Fintraffic freshness,
  backoff and disconnected replay. The dataset covers sampled Baltic traffic.
  Shared network access remains outside the local trust boundary.
