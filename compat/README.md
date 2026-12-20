# PsychoScript VM smoke test

Run from the project root with Node.js 24 and a built `holo`. No package install,
network access, or Blood source checkout is required.

```sh
HOLO=./target/debug/holo node compat/parity.mjs
```

`HOLO` defaults to `holo` on `PATH`. The harness opens a disposable root,
runs `holo --root DIR script compat/smoke.js`, checks `result` against a
known answer, and removes the root. It sends the same source to the upstream
`psychoscript-blood --eval` and compares its successful `value` to Rust's
result. Object key order is ignored; array order and JSON types must match.
The fixture exercises filtering, closures, vector sums, Unicode and JSON.
It covers pure script results only. Blood's CLI has no Holo `world` bindings;
`--file` also installs upstream benchmark tools, so the test uses `--eval`.

A missing `psychoscript-blood` on `PATH` prints **SKIP** after a passing
baseline and exits zero. Set `REQUIRE_BLOOD=1` to require both VMs, or point
`PSYCHOSCRIPT_BLOOD` at an existing native executable (also required if set):

```sh
HOLO=./target/debug/holo PSYCHOSCRIPT_BLOOD=/path/to/psychoscript/blood/bin/psychoscript-blood node compat/parity.mjs
```

Any mismatch, failed command, timeout (15 seconds per invocation), or malformed
result fails the test. `node --test compat/parity.test.mjs` checks the harness
with executable doubles on POSIX systems. Those tests do not establish VM parity.

## Upstream readiness (2026-12-19)

- The local debug `holo` passed the known-answer check. The native Blood
  comparison skipped because the CLI was unavailable.
- At the [PsychoScript revision used by Holo](https://github.com/anomalyco/psychoscript/tree/e51492a4010f5341ea0786803a53aeaa5a9eec96/blood),
  the standalone Rust embedder `blood/crates/psychoscript-blood` is version
  `0.0.0`, unpublished, and requires Rust 1.99.1. Its `build.rs` links an
  already-built `blood/bin/libpsychoscript_blood` through the C11 ABI.
  Adding the crate alone would leave that library missing.
- The upstream build requires Blood 0.0.4 with its standard library store.
  [deps.sh](https://github.com/anomalyco/psychoscript/blob/e51492a4010f5341ea0786803a53aeaa5a9eec96/blood/psychoscript/deps.sh)
  also expects `pkg/regex` from `anomalyco/blood-private` at
  `8fa77ba34a6cc500cb5905f9ccae40c7bd6123f9` and attempts a private fetch
  if absent. The harness never invokes that build.
- [Public Blood](https://github.com/anomalyco/blood) advertised five compiled
  tools; its repository listed no compiler source, tags, releases or Actions
  artifacts. [PsychoScript releases](https://github.com/anomalyco/psychoscript/releases)
  through v0.20.0 showed no native CLI or library assets. Neither `blood` nor
  `psychoscript-blood` was on the inspection host's `PATH`.

An existing upstream native CLI is sufficient for this comparison. A public
source build still needs both the toolchain and the matching regex package.
Cross-VM parity remains unverified until both PASS lines appear.
