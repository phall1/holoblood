#!/bin/sh
# Builds web/player.wasm. Needs the wasm32-unknown-unknown target and Binaryen's wasm-opt.
set -eu
cd "$(dirname "$0")/.."
PATH=$PATH:/opt/homebrew/opt/binaryen/bin
RUSTFLAGS="-Ctarget-feature=+simd128 --remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/holorune" \
    cargo gc build --locked -p holorune-player --profile player --target wasm32-unknown-unknown --target-dir target
wasm-opt -O3 --enable-simd --enable-bulk-memory --enable-bulk-memory-opt --enable-nontrapping-float-to-int \
    --enable-sign-ext --enable-mutable-globals --enable-reference-types --enable-multivalue \
    --enable-call-indirect-overlong --strip-debug --strip-producers --strip-target-features \
    target/wasm32-unknown-unknown/player/holorune_player.wasm -o player/web/player.wasm
if LC_ALL=C grep -aFq "$HOME/" player/web/player.wasm; then
    echo "player.wasm contains a local user path" >&2
    exit 1
fi
wc -c player/web/player.wasm
