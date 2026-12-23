#!/bin/sh
# Builds the engine for browsers: site/holoblood.js and site/holoblood_bg.wasm.
# Needs Blood, Clang, wasm-ld and Binaryen's wasm-opt. Run tools/compose-assets and rebuild holo afterwards.
set -eu
cd "$(dirname "$0")/../.."
PATH=$PATH:/opt/homebrew/opt/binaryen/bin
mkdir -p build
blood build web --target wasm32-unknown-unknown --emit cdylib --opt "${1:-s}" -o build/web-linked.wasm
wasm-opt -O3 --enable-simd --enable-bulk-memory --enable-bulk-memory-opt --enable-nontrapping-float-to-int \
    --enable-sign-ext --enable-mutable-globals --strip-debug --strip-producers --strip-target-features \
    build/web-linked.wasm -o build/web.wasm
if LC_ALL=C grep -aFq "$HOME/" build/web.wasm; then
    echo "holoblood_bg.wasm contains a local user path" >&2
    exit 1
fi
command mv -f build/web.wasm site/holoblood_bg.wasm
command cp -f packages/web/holoblood.js site/holoblood.js
command rm -f build/web-linked.wasm
wc -c site/holoblood_bg.wasm
