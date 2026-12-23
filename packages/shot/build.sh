#!/bin/sh
# Builds site/shot/shot.wasm. Needs Blood, Clang and wasm-ld.
set -eu
cd "$(dirname "$0")/../.."
mkdir -p site/shot build
blood build shot --target wasm32-unknown-unknown --emit cdylib --opt "${1:-2}" -o build/shot.wasm
if LC_ALL=C grep -aFq "$HOME/" build/shot.wasm; then
    echo "shot.wasm contains a local user path" >&2
    exit 1
fi
command mv -f build/shot.wasm site/shot/shot.wasm
wc -c site/shot/shot.wasm
