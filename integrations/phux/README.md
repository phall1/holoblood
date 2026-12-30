# HoloBlood for phux

Your phux agents as a live galaxy in a pane. Every two seconds
[`fleet.sh`](fleet.sh) counts agents by state (`phux agent list`) and pipes
the counts into `holo term` running [`fleet.holo`](fleet.holo):

- **working** agents add spiral arms (2 + working, up to 8) and spin it faster;
- **blocked** agents make the core throb, harder the more are waiting.
- each star belongs to an agent state in proportion to the fleet: working
  stars glow cyan, blocked ones red on the heartbeat, done ones violet, and the
  rest fade back.

Needs `holo` on `PATH` (`blood build holo.main --release -o build/holo` from the
repository root, then add `build/`) or `HOLO_BIN`. Extra arguments go to `holo term`: `--fps 60` for the smoothest spin on
this Mac's own panes (about 6 MB/s), or `--fps 10 --max 480` for a phone over a slow link.

```sh
phux plugin install phall1/holoblood/integrations/phux   # or: phux plugin link integrations/phux
phux config reload
```

## On phux 2.0: a tile

```sh
sh integrations/phux/tile.sh
```

[`tile.sh`](tile.sh) opens the galaxy beside the pane it runs in, as a block of its own, drawn by
the desktop app itself. Drag to turn it, use the wheel to zoom, Space to stop and Home to
start over. It draws only while somebody looks, and closing it ends it. Extra arguments go to
`holo tile`, such as `--fps 60`. The plugin has it as **HoloBlood: agent galaxy tile**.

Scripts and agents use it as any other tile:

```sh
phux agent surface snapshot @7 --out galaxy.png
phux agent page drag @7 100 100 300 200
```

Any x/y/z program can be one: `phux creator run -- holo tile demo/orbit.holo`, or
[`demo/fern.holo`](../../demo/fern.holo), a fern that winds into a galaxy and back every 20 seconds. phux keeps it in
the session `intake` until it is placed with `phux mv @7 @3`. `--watch FILE` reads inputs from a
JSON file as it changes, which is how `tile.sh` passes the counts.

## In any terminal: a pane

Open **HoloBlood: agent galaxy** from the palette, or run `sh integrations/phux/fleet.sh` in a pane.

Edit `fleet.holo` while it runs; a saved change takes over on the next frame
and a broken one keeps the last good program.
