# PsychoScript compatibility checks

From the project root, with Node.js 24 on POSIX:

```sh
cargo gc build --locked --bin holo
HOLO=./target/debug/holo node compat/parity.mjs
HOLO=./target/debug/holo node --test compat/parity.test.mjs
```

`HOLO` defaults to `holo` on `PATH` in the harness. The tests use the local
debug build by default and skip the integration test if it is absent. The
protocol test uses fixed responses to exercise the CLI parser. Neither Node
command downloads packages, builds Blood or reads a personal session.

The Rust baseline opens a disposable session, commits two linked nodes and
a selection, then exports `holorune.world/1` in a separate process. It checks
the entire export, including revision, after an exception, step exhaustion
(2,000,000), oversized JSON result (4 MiB) and oversized source (256 KiB).
The first three failures follow a staged removal. The source limit applies
before execution. Each child has a separate 15-second watchdog.

Both CLIs receive identical source for six cases:

- Nested JSON, closures, Unicode, `Uint8Array` wrapping and shared subarray writes.
- Regex captures and a failed match, exercising the VM's regex implementation.
- Parsing 256 nested JSON arrays and objects inside a callback, returning only
  their length and type to stay within Holo's host conversion depth limit.
- A thrown `TypeError` with diagnostic kind, first message line and location.
- Rejection of a raw typed array at the JSON boundary (`InvalidDataValue`;
  ignore the optional type prefix and conversion advice).
- Reading the same Rust export as a literal and following the selected node's link.

Rust must match known answers before comparison. Object key order is ignored;
JSON types and array order matter. Blood `--eval` must exit 0 with `ok: true`
for values, or 1 with `ok: false` and the expected diagnostic for errors.
Suspension, malformed output, a broken executable or a timeout fails the run.
An absent `psychoscript-blood` on `PATH` prints **SKIP** and exits zero after
Rust passes. Require it with `REQUIRE_BLOOD=1` or set its path explicitly:

```sh
HOLO=./target/debug/holo PSYCHOSCRIPT_BLOOD=/path/to/psychoscript/blood/bin/psychoscript-blood node compat/parity.mjs
```

**A Blood CLI pass covers only these six cases.** `--eval` has no Holo
bindings or host limit controls. `--file` installs benchmark tools. World
mutation, rollback, matched limits, cancellation and typed-array lending
still need a real Blood host. Holo's synchronous CLI has no cancellation
API. Exercise the pinned Rust runtime's host interruption, drop cancellation,
timeout and zero-copy lending directly from its Cargo checkout after building Holo:

```sh
cargo gc test --locked --manifest-path "${CARGO_HOME:-$HOME/.cargo}"/git/checkouts/psychoscript-*/b753e79/rust/Cargo.toml \
  -p psychoscript --no-default-features --features compiler,preserve-order \
  --test block_async --test api -- interrupt dropping_future_cancels typed_array_zero_copy_lend
```

The upstream test workspace uses its own lockfile and may fetch extra crates.
Check that **four** tests ran across the two binaries.

## Verification on 2026-12-20

With Holo pinned to `b753e79` (PsychoScript 0.10.3), the locked debug build,
Rust baseline, both Node tests and four targeted upstream Rust tests passed.
All 84 upstream tests in these three suites passed with debug info disabled
to match Holo's `[profile.dev] debug = 0`:

```sh
CARGO_PROFILE_TEST_DEBUG=0 cargo gc test --locked \
  --manifest-path "${CARGO_HOME:-$HOME/.cargo}"/git/checkouts/psychoscript-*/b753e79/rust/Cargo.toml \
  -p psychoscript --no-default-features --features compiler,preserve-order \
  --test block_async --test engine_caps --test api --no-fail-fast
```

### Why the nested JSON test differs by profile

With upstream's default test profile (omit `CARGO_PROFILE_TEST_DEBUG=0`),
83 of 84 passed: `block_async` 11/11, `engine_caps` 32/32 and `api` 40/41.
The [deep-value test](https://github.com/anomalyco/psychoscript/blob/b753e7989404c5d481a6fa87766e6d4df90a7934/rust/crates/psychoscript/tests/api.rs#L524)
failed on the 256-level parse with `RangeError: Maximum call stack size exceeded`.
It also failed alone and with `RUST_MIN_STACK=8388608`. The isolated test
passed with debug info disabled and in release. The same parse in Holo
returned `[1, "object"]`.

The guard that fires at 256 is the **native stack budget**. Both
[`Parser::object` and `Parser::array`](https://github.com/anomalyco/psychoscript/blob/b753e7989404c5d481a6fa87766e6d4df90a7934/rust/crates/psychoscript/src/convert.rs#L2134-L2139)
reject either `depth > 512` or `vm.stack_spent()` with that same error
([array guard](https://github.com/anomalyco/psychoscript/blob/b753e7989404c5d481a6fa87766e6d4df90a7934/rust/crates/psychoscript/src/convert.rs#L2367-L2372)).
At depth 256 only the latter can fire.
[`stack_spent`](https://github.com/anomalyco/psychoscript/blob/b753e7989404c5d481a6fa87766e6d4df90a7934/rust/crates/psychoscript/src/vm.rs#L2697-L2702)
measures the distance from the VM's stack base to a local byte against a
[512 KiB per-run budget](https://github.com/anomalyco/psychoscript/blob/b753e7989404c5d481a6fa87766e6d4df90a7934/rust/crates/psychoscript/src/run.rs#L40-L42).
A larger OS thread stack leaves that budget unchanged. Holo's 48-level
host conversion cap applies to the shallow return value here.

On `aarch64-apple-darwin`, rustc 1.100.0, the two unoptimized `api` test
binaries had these stack frame sizes in bytes. I used `nm` and `objdump -d`
on the `Parser<false, false>` symbols used with default limits, adding the
saved registers and local allocation in each function prologue. `token` is
inlined in `value`; each recursive level adds `value` plus one container.

| Test debug info | `value` | `array` | `object` | Bytes per array / object level |
| --- | ---: | ---: | ---: | ---: |
| Full | 608 | 1,072 | 1,120 | 1,680 / 1,728 |
| Off | 448 | 912 | 976 | 1,360 / 1,424 |

That saves 80 KiB across 256 array levels, leaving more room for the VM
and callback frames that share the budget. For an isolated reproduction,
run the upstream test with each profile:

```sh
ps_test() {
  cargo gc test --locked --manifest-path "${CARGO_HOME:-$HOME/.cargo}"/git/checkouts/psychoscript-*/b753e79/rust/Cargo.toml \
    -p psychoscript --no-default-features --features compiler,preserve-order \
    --test api "$@" -- built_ins_that_recurse
}
ps_test
CARGO_PROFILE_TEST_DEBUG=0 ps_test
ps_test --release
```

`compat/parse-depth.js` separately measures the deepest successful array
and object parse inside a callback. The upstream `run` example sets a
two-second timeout, selecting `Parser<false, true>`; its measured depths
are specific to that call path and toolchain. The upstream test uses
default limits, while Holo enables heap metering (`Parser<true, true>`).
Separate 256-level calls in the example confirmed that arrays and objects
each failed with full debug info and each passed with debug info off.
The three commands below printed `ok: [240,236]`, `ok: [319,309]` and
`ok: [512,512]` respectively (array first). Check the printed result:
the example also exits zero when it prints a script error.

```sh
probe() {
  cargo gc run --locked --manifest-path "${CARGO_HOME:-$HOME/.cargo}"/git/checkouts/psychoscript-*/b753e79/rust/Cargo.toml \
    -p psychoscript --no-default-features --features compiler,preserve-order \
    --example run "$@" -- "$PWD/compat/parse-depth.js"
}
probe
CARGO_PROFILE_DEV_DEBUG=0 probe
probe --release
```

### Blood availability

Neither `blood` nor `psychoscript-blood` was on `PATH`. The optional
comparison skipped; strict mode failed with `ENOENT`. Cross-VM parity is open.

GitHub's [Blood main tree](https://github.com/anomalyco/blood/tree/5a34411bb54248d821159028fedd37de91f726ec)
contained documentation, a license and an issue template. The five advertised
tools do not include the compiler. GitHub listed only `main`, zero tags,
[releases or prereleases](https://github.com/anomalyco/blood/releases) and
zero Actions artifacts. [PsychoScript releases](https://github.com/anomalyco/psychoscript/releases)
through v0.20.0 had no attached assets or prereleases.

| PsychoScript source | Blood compiler + standard library store | `blood-private` commit for `pkg/regex` |
| --- | --- | --- |
| [Current Holo pin b753e79](https://github.com/anomalyco/psychoscript/tree/b753e7989404c5d481a6fa87766e6d4df90a7934/blood) | 0.0.14 | [fa3b06aaa70883de78210261f31c79247f118a2d](https://github.com/anomalyco/psychoscript/blob/b753e7989404c5d481a6fa87766e6d4df90a7934/blood/psychoscript/deps.sh) |
| [Previous pin e51492a (historical)](https://github.com/anomalyco/psychoscript/tree/e51492a4010f5341ea0786803a53aeaa5a9eec96/blood) | 0.0.4 | [8fa77ba34a6cc500cb5905f9ccae40c7bd6123f9](https://github.com/anomalyco/psychoscript/blob/e51492a4010f5341ea0786803a53aeaa5a9eec96/blood/psychoscript/deps.sh) |

Both package manifests depend on `regex`. GitHub's contents API returned
404 for `anomalyco/blood-private/pkg/regex` at each pin. `deps.sh` checks
`BLOOD_REPO` or a local checkout, then a cache and a private Git fetch.
Neither package was available here. Public Blood and PsychoScript repositories
and the Rust embedder declare MIT; verify the actual compiler, standard library
and regex distribution terms when available.

The current pin declares C11 ABI **1** in
[`abi.blood`](https://github.com/anomalyco/psychoscript/blob/b753e7989404c5d481a6fa87766e6d4df90a7934/blood/psychoscript/src/abi.blood)
and [`ffi.rs`](https://github.com/anomalyco/psychoscript/blob/b753e7989404c5d481a6fa87766e6d4df90a7934/blood/crates/psychoscript-blood/src/ffi.rs).
All 30 public Rust FFI function names have corresponding export annotations.
The 34 non-private `ps_*` function signatures in `abi.blood` match across
revisions, despite the README's count of 22. The unpublished MIT
`psychoscript-blood` 0.0.0 crate requires Rust 1.99.1; its build script links
an existing `blood/bin/libpsychoscript_blood`. Source inspection cannot verify
binary compatibility. Once both build inputs are available, run upstream
`./build.sh --smoke` in `blood/`, check the generated header and linked
`ps_abi_version()`, then exercise the host contract before any Holo feature.
