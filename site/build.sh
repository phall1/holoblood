#!/bin/sh
# Writes site/worlds/ from demo/ and copies the player to site/player/. Needs a built `holo`.
set -eu
cd "$(dirname "$0")/.."
holo=$PWD/build/holo
rooms=$(mktemp -d "${TMPDIR:-/tmp}/holoblood-site.XXXXXX")
trap 'rm -rf "$rooms"' EXIT
mkdir -p site/worlds site/player
world() { # name script
    "$holo" --root "$rooms" -s "$1" open > /dev/null
    "$holo" --root "$rooms" -s "$1" script "$2" > /dev/null
    "$holo" --root "$rooms" -s "$1" export > "site/worlds/$1.json"
}
world becoming demo/becoming.js
world relay demo/room.js
world assembly demo/assembly.js
world sort demo/bubble-sort.js
world charts demo/charts.js
world ncsx demo/ncsx.js
command cp -f demo/portrait.holo site/worlds/
command cp -f player/web/index.html player/web/*.js player/web/player.wasm site/player/
du -sh site
