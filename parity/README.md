# Comparing with the Rust build

HoloRune was first written in Rust, up to commit `f538ba3`. These scripts run the same commands
through that `holo` and this one and compare replies, session files and pictures.

```sh
tools/rust-reference --holo     # build/rust/: the Rust browser modules and `holo`; needs Rust 1.100
R=$PWD/build/rust/holo H=$PWD/build/holo
for s in commands mcp sessions viewer scripts temporaries frames; do python3 parity/$s.py $R $H; done
tools/parity-engine $H $R --pictures
node packages/web/compare.mjs
node packages/player/compare.mjs
```

`workflow.py`, `artifacts.py` and `mcp_tests.py` need only one binary: `python3 parity/workflow.py $H`.
They are the Rust integration tests, assertion for assertion.

## Known differences

- `commands`: 2 steps, last digits of `Math` in a script, and the session files that hold them.
- `scripts`: error wording, UTC dates, `Intl` formats and last digits of `Math`.
- `frames`: at most 2 of 255 per channel, 3 on satellite imagery. Parity here needs a Rust build with
  a stable triangle sort; the original orders equal depths by chance.
- Composed pages carry the browser engine, so `pages.py` sets it aside.
