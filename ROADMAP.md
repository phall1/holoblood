# Integration ledger

Keep GitHub Actions disabled. Run checks locally. The script contract and
`holoblood.world/1` interchange are the compatibility boundary.

## Spatial and visual workspaces · 2026-12-21

The native scene, window and headless output share the depth-tested Metal
painter and world style. Earth and compute particles run on the GPU.
Static PBR mesh inspection uses Studio's WebGL renderer. Atlas handles tiled
cartography; external providers require explicit opt-in. Composition and
Maritime Observatory remain independent offline browser hosts.

Reproduce the image-to-case path with `node compare/check.cjs build/holo`
using the same Playwright setup as `compose/check.cjs`. Run each adapter's
checks in its own pinned environment. The [workspace index](README.md#choose-a-workspace)
links datasets, licenses and model limitations. These individual checks do
not establish open-world location accuracy, image authenticity or a product
quality comparison with another service.

## Stack: Blood, with the file as the contract · 2026-12-22

HoloBlood was written in Rust until `f538ba3` and is now written in Blood 0.0.19. The files, commands,
MCP replies and pictures are the same; [`parity/`](parity/README.md) checks them against the last
Rust build and lists the known differences. [Measurements](perf/README.md) compare the two.

- **Platforms:** the native tools draw with Metal and run on macOS only. The Rust build's wgpu could
  also target Linux and Windows. Browser builds are unaffected.
- **Rust programs** can no longer embed the engine or its canvas.
- **PsychoScript** runs on [its Blood VM](https://github.com/anomalyco/psychoscript/tree/dev/blood).
  Our fixes in [`patches/`](patches) aren't upstream. Drop each one when upstream has it.
- **Branch `engine-tuned`** is an unmerged speed prototype of the old Rust engine.

## Dependencies

- `deps.sh` pins PsychoScript and Blood's `regex` package by commit. To move a pin, change it there,
  run `./deps.sh`, the package tests, `parity/scripts.py` and `parity/temporaries.py`.
- Blood is pinned at 0.0.19. After an upgrade recheck `packages/cells`, which relies on how `std.hot`
  documents its handles, and run every script in `parity/`.
- Baku 0.7.5: check both snapshot and delta streaming against a disposable scene before changing the
  decoder. Skipping a revision must be refused.
- Keep private sessions and credentials out of fixtures and commits.

## Local engine delivery

- [Transactional plans](examples/baltic.json) share one native API across
  the CLI, MCP and Blood callers. The checked-in maritime inputs produce 7,009 entities,
  2,671 documentary edges and 966 fixes. Native traversal distinguishes
  effective and retrieval times. Spherical searches return source metadata.
- [Measurements](perf/README.md) cover projection, seek, frame, layout,
  snapshot and sampled Metal allocation. Large layouts use deterministic sampled repulsion once
  exact work exceeds budget. Headless sequences reuse GPU resources.
- Linked views share selection and playback. [Visibility tests](packages/scene/visibility_tests.blood)
  cover horizon clipping, missing measurements and uncertainty. Terrain uses
  [bounded grids](terrain/README.md); sparse volume meshes retain bin membership.
  Occlusion uses spheres, with conservative omissions for intersecting fills.
- [Operator exports and live feeds](maritime/README.md) cover POSIX identity,
  source grants, expiry, authenticated audit receipts, Fintraffic freshness,
  backoff and disconnected replay. The dataset covers sampled Baltic traffic.
  Shared network access remains outside the local trust boundary.
