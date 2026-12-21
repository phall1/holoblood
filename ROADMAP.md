# Integration ledger

Keep GitHub Actions disabled. Run checks locally. The script contract and
`holorune.world/1` interchange are the compatibility boundary.

## Blood compiler / VM

**Blocked upstream, 2026-12-20.** [Compatibility evidence](compat/README.md)
records the public release checks, compiler requirements and inaccessible
regex pins. The Rust baseline runs today. Cross-VM results require an
actual Blood toolchain and its dependencies.

Watch [Blood](https://github.com/anomalyco/blood) source, releases and
prereleases. At initial inspection the repository had no public compiler;
the [Blood VM](https://github.com/anomalyco/psychoscript/tree/dev/blood)
also needs the pinned regex package from `blood-private`. Check both gates.
An OpenCode automation checks GitHub every 12 hours for 60 days and sends
one follow-up here when compiler candidates appear. Check manually after expiry.

1. Verify source provenance, required compiler version, package pin, C ABI and licensing.
2. Run `compat/` against both VMs. Compare structured values, errors,
   typed arrays, cancellation, resource caps and the same persisted world.
3. Only after parity, add the Blood embedder behind an opt-in Cargo feature.
   Retain Rust for reproducibility and compare end-to-end frame timings
   before moving any numerical kernel.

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
