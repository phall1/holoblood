#!/bin/sh
# Runs player/check.mjs, the browser check, on build/player instead of player/web. Its pictures go to
# build/player-check/shots. PLAYWRIGHT names a package.json that has playwright-core installed.
set -eu
cd "$(dirname "$0")/../.."
root=$PWD
command rm -rf build/player-check
mkdir -p build/player-check
command cp -f player/check.mjs build/player-check/
ln -s "$root/build/player" build/player-check/web
ln -s "$root/player/refs" build/player-check/refs
PLAYWRIGHT=${PLAYWRIGHT:-$root/atlas/package.json} node build/player-check/check.mjs
