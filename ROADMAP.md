# Where this is going

**One file, one player.** The browser player and the desktop app build the same scene with the same
code. Anything the desktop draws has to play in a page.

**Blood throughout.** What isn't Blood is there because something else reads it: scripts that agents
write, one JavaScript file that starts the player in a browser, HTML and CSS for the site, and shaders.

## Pins

Blood moves fast and breaks things before 1.0, so everything is pinned and moved on purpose.
`tools/update-blood` moves all of it at once:

- the compiler, in `workspace.blood`, to the newest release
- Blood's own packages, in `package.lock`, to the commit of that release
- PsychoScript, the script engine, in `deps.sh`, to its newest commit, with our fixes from `patches/`

If a patch no longer applies, check whether upstream fixed the problem before porting it.
`packages/cells` depends on how `std.hot` lays out its handles: read that again after each move.

## Next

- Reading and writing JSON is about 2.5 times slower than the Rust version was.
- Linux and Windows desktop builds. Blood's window library runs there; our renderer only speaks Metal.
- Upstream our PsychoScript fixes.

Checks run locally. A push to `main` publishes `site/` to holoblood.phall.io. It does not rebuild the world files; those need the macOS `holo` binary, and the committed `site/` is what ships.
