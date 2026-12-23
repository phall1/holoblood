#!/usr/bin/env python3
"""Writes `room.blood` from `demo/room.js`, which the program carries. `--check` only compares."""
import pathlib, sys

here = pathlib.Path(__file__).resolve().parent
text = (here / "../../demo/room.js").read_text()
quoted = text.replace("\\", "\\\\").replace('"', '\\"').replace("$", "\\$").replace("\n", "\\n")
want = f'/// Written by `embed.py` from `demo/room.js`. Do not edit.\nnamespace holo\n\nconst ROOM: str = "{quoted}"\n'
target = here / "room.blood"
if "--check" in sys.argv:
    sys.exit(0 if target.read_text() == want else "room.blood is out of date: run packages/cli/embed.py")
target.write_text(want)
