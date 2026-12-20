# Integration ledger

Keep GitHub Actions disabled. Run checks locally. The script contract and
`holorune.world/1` interchange are the compatibility boundary.

## Blood compiler / VM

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

Rune and Psychoscript track explicit upstream commits in Cargo.toml. For
each bump, run the local test suite, headless render and live viewer checks.
For Baku updates, check both snapshot and delta streaming against a disposable
scene before changing the decoder. Keep private sessions and credentials
out of fixtures and commits.

## Beyond the first local engine

- Profile realistic large sessions before replacing CPU projection, force
  layout or JSON snapshots. Measure seek latency, frame time and peak GPU
  memory with identical scenes. Validate occlusion and missing-data semantics
  before adding terrain tiles, volumetric density or uncertainty rendering.
- For multi-operator deployments, define identity, per-source read rights,
  retention and tamper-evident audit history before exposing a shared service.
  Today the local operator controls all clients with access to a session.
- Feed adapters can already consume streams. Add provider-specific refresh,
  freshness alarms and disconnected-mode behavior when a real feed contract
  and its redistribution rights are available.
