#!/bin/sh
# Builds build/web/{holorune.js,holorune_bg.wasm}, which replace the files of the same name in site/.
# Needs Blood, Clang, wasm-ld and Binaryen's wasm-opt.
set -eu
cd "$(dirname "$0")/../.."
PATH=$PATH:/opt/homebrew/opt/binaryen/bin
mkdir -p build/web
blood build web --target wasm32-unknown-unknown --emit cdylib --opt "${1:-s}" -o build/web/linked.wasm
wasm-opt -O3 --enable-simd --enable-bulk-memory --enable-bulk-memory-opt --enable-nontrapping-float-to-int \
    --enable-sign-ext --enable-mutable-globals --strip-debug --strip-producers --strip-target-features \
    build/web/linked.wasm -o build/web/holorune_bg.wasm
command rm -f build/web/linked.wasm
command cp -f packages/web/holorune.js build/web/holorune.js
if LC_ALL=C grep -aFq "$HOME/" build/web/holorune_bg.wasm; then
    echo "holorune_bg.wasm contains a local user path" >&2
    exit 1
fi
wc -c build/web/holorune_bg.wasm
