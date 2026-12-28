#!/bin/sh
# Your phux agents as a HoloBlood tile beside this pane (phux 2.0): drag to
# orbit, wheel to zoom, Space to stop, Home to reset. Close the tile to end it.
# HOLO_BIN / PHUX_BIN override the binaries; extra args go to `holo tile`.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
holo=$(command -v "${HOLO_BIN:-holo}") || { echo 'holo not found: build it (blood build holo.main --release -o build/holo) and put build/ on PATH, or set HOLO_BIN' >&2; exit 127; }
phux=${PHUX_BIN:-phux}
beside=${PHUX_TERMINAL_ID:+@${PHUX_TERMINAL_ID#@}}
work=$(mktemp -d "${TMPDIR:-/tmp}/holo-tile.XXXXXX")

counts() {
  "$phux" agent list 2>/dev/null |
    awk -F '\t' 'NF >= 4 { c[$4]++; n++ }
      END { printf "{\"working\":%d,\"blocked\":%d,\"done\":%d,\"total\":%d}\n", c["working"], c["blocked"], c["done"], n }' > "$work/new" &&
    mv -f "$work/new" "$work/fleet.json"
}
# Whether the galaxy is there, and which block it is.
block() {
  "$phux" ls --json 2>/dev/null | tr -d ' \n' | grep -o '"at":"@[0-9]*","host":"[a-z0-9]*","creator":"io\.phall\.holo\.agent-galaxy"' | head -1 | cut -d'"' -f4
}

if [ -n "$(block)" ] && pgrep -f 'holo tile .*--id agent-galaxy' >/dev/null; then echo "The galaxy is open already: $(block)"; rm -rf "$work"; exit 0; fi
counts || true
(
  trap '' HUP
  "$phux" creator run -- "$holo" tile "$here/fleet.holo" --id agent-galaxy --title 'Agent galaxy' --watch "$work/fleet.json" \
    --inputs '{"working":0,"blocked":0,"done":0,"total":0}' "$@" 2>"$work/log" &
  run=$!
  while kill -0 "$run" 2>/dev/null; do counts || true; sleep 2; done
  rm -rf "$work"
) </dev/null >/dev/null 2>&1 &

tries=0
until at=$(block) && [ -n "$at" ]; do
  tries=$((tries + 1))
  if [ "$tries" -gt 20 ]; then echo 'the tile did not open:' >&2; cat "$work/log" >&2 2>/dev/null; exit 1; fi
  sleep 0.5
done
case $beside in '') echo "The galaxy is $at; place it with: phux mv $at PANE" ;; *) "$phux" mv "$at" "$beside" --split v ;; esac
