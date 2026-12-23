#!/bin/sh
# Builds build/player/: player.wasm from Blood, beside the page, scripts and sample worlds in player/web.
# Needs Blood, Clang, wasm-ld and Binaryen's wasm-opt.
set -eu
cd "$(dirname "$0")/../.."
PATH=$PATH:/opt/homebrew/opt/binaryen/bin
mkdir -p build/player
blood build player --target wasm32-unknown-unknown --emit cdylib --opt "${1:-2}" -o build/player-linked.wasm
wasm-opt -O3 --enable-simd --enable-bulk-memory --enable-bulk-memory-opt --enable-nontrapping-float-to-int \
    --enable-sign-ext --enable-mutable-globals --strip-debug --strip-producers --strip-target-features \
    build/player-linked.wasm -o build/player/player.wasm
command rm -f build/player-linked.wasm
for file in index.html player.js gpu.js bubble-sort.json bridge.json; do command cp -f "player/web/$file" build/player/; done
if LC_ALL=C grep -aFq "$HOME/" build/player/player.wasm; then
    echo "player.wasm contains a local user path" >&2
    exit 1
fi
wc -c build/player/player.wasm
