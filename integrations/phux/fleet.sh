#!/bin/sh
# Your phux agents as a live HoloBlood galaxy: every two seconds, count agents
# by state and pipe the counts into `holo term` as program inputs.
# HOLO_BIN / PHUX_BIN override the binaries; extra args go to `holo term`.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
holo=${HOLO_BIN:-holo}
phux=${PHUX_BIN:-phux}
command -v "$holo" >/dev/null || { echo "holo not found: build it (`blood build holo.main --release -o build/holo`) and put build/ on PATH, or set HOLO_BIN" >&2; exit 127; }
while :; do
  "$phux" agent list 2>/dev/null |
    awk -F '\t' 'NF >= 4 { c[$4]++; n++ }
      END { printf "{\"working\":%d,\"blocked\":%d,\"done\":%d,\"total\":%d}\n", c["working"], c["blocked"], c["done"], n }' || true
  sleep 2
done | exec "$holo" term "$here/fleet.holo" --inputs '{"working":0,"blocked":0,"done":0,"total":0}' "$@"
