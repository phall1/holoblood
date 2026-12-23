#!/bin/sh
# Regenerates what site/ gets from the rest of the repository, then the copy of the engine that
# composed pages carry. Rebuild `holo` afterwards.
set -eu
cd "$(dirname "$0")/.."
sh packages/web/build.sh
command cp -f demo/resonance.holo demo/portrait.holo site/
node web/gallery.mjs
tools/compose-assets
