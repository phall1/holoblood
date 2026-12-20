#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/holorune"
cargo gc build --locked -p holorune-web --target wasm32-unknown-unknown --release --target-dir target
wasm-bindgen --target web --no-typescript --out-dir site --out-name holorune \
    target/wasm32-unknown-unknown/release/holorune_web.wasm
cp demo/resonance.holo site/resonance.holo
cp demo/portrait.holo site/portrait.holo
node web/gallery.mjs
if LC_ALL=C grep -aFq "$HOME/" site/holorune_bg.wasm; then
    echo "Wasm contains a local user path" >&2
    exit 1
fi
