#!/bin/sh
# Builds player/web/player.wasm, which plays beside the page and scripts there.
# Needs Blood, Clang, wasm-ld and Binaryen's wasm-opt.
set -eu
cd "$(dirname "$0")/../.."
PATH=$PATH:/opt/homebrew/opt/binaryen/bin
mkdir -p build
blood build player --target wasm32-unknown-unknown --emit cdylib --opt "${1:-2}" -o build/player-linked.wasm
wasm-opt -O3 --enable-simd --enable-bulk-memory --enable-bulk-memory-opt --enable-nontrapping-float-to-int \
    --enable-sign-ext --enable-mutable-globals --strip-debug --strip-producers --strip-target-features \
    build/player-linked.wasm -o build/player.wasm
if LC_ALL=C grep -aFq "$HOME/" build/player.wasm; then
    echo "player.wasm contains a local user path" >&2
    exit 1
fi
command mv -f build/player.wasm player/web/player.wasm
command rm -f build/player-linked.wasm
wc -c player/web/player.wasm
