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

In the terminal UI, open **HoloBlood: agent galaxy** from the palette. In the
desktop app, run `sh integrations/phux/fleet.sh` in any pane: Rune draws the
Kitty frames on desktop and phone.

Edit `fleet.holo` while it runs; a saved change takes over on the next frame
and a broken one keeps the last good program.
