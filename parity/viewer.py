#!/usr/bin/env python3
"""Compares `show`, `play` and `capture` in two builds.

    parity/viewer.py REFERENCE CANDIDATE [--windows]

Refusals must match, and all of them come before a window would open. Captures are drawn offscreen;
their text is each build's own, so only their size and that they hold a picture is checked. With
--windows it also opens each kind of window for three seconds and closes it by its process id.
"""
import json, os, pathlib, struct, subprocess, sys, tempfile, time

import frames

HERE = pathlib.Path(__file__).resolve().parent.parent
REFERENCE, CANDIDATE = (os.path.abspath(p) for p in sys.argv[1:3])
REFUSED = [
    ["-s", "none", "show"], ["-s", "none", "show", "--linked"], ["-s", "../x", "show"], ["show", "extra"],
    ["-s", "none", "capture", "a.png"], ["-s", "none", "capture", "a.png", "--linked"], ["capture", "taken.png"], ["capture", "taken.png", "--linked"], ["capture", ""],
    ["play"], ["play", "missing.holo"], ["play", "bad.holo"], ["play", "text.holo"], ["play", str(HERE / "demo/orbit.holo"), "--inputs", "[]"],
]
total = differs = 0


def check(name, ok, *detail):
    global total, differs
    total += 1
    if not ok:
        differs += 1
        print("DIFFERS", name, *detail)


def run(binary, folder, args):
    p = subprocess.run([binary, *args], capture_output=True, cwd=folder, timeout=60)
    # Usage text is each parser's own, and the reference's window library reports its frame times.
    said = [line for line in p.stderr.splitlines() if not line.startswith(b"rune: ")]
    return (p.returncode,) if p.returncode == 2 else (p.returncode, p.stdout, said)


def stays_open(binary, folder, args):
    p = subprocess.Popen([binary, *args], cwd=folder, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        time.sleep(3)
        return p.poll() is None
    finally:
        p.terminate()
        p.communicate(timeout=10)


with tempfile.TemporaryDirectory() as left, tempfile.TemporaryDirectory() as right:
    for folder in (left, right):
        subprocess.run([REFERENCE, "demo"], check=True, capture_output=True, cwd=folder)
        for name, text in {"taken.png": "keep", "bad.holo": "{}", "text.holo": "nope"}.items():
            pathlib.Path(folder, name).write_text(text)
    for args in REFUSED:
        want, got = run(REFERENCE, left, args), run(CANDIDATE, right, args)
        check(" ".join(args), want == got and want[0] != 0, "\n  want", want, "\n  got ", got)
    check("the taken file is kept", all(pathlib.Path(f, "taken.png").read_text() == "keep" for f in (left, right)))
    for args in (["capture", "one.png"], ["capture", "two.png", "--linked"]):
        want, got = run(REFERENCE, left, args), run(CANDIDATE, right, args)
        check(" ".join(args), want == got and want[0] == 0, want, got)
        sizes = [struct.unpack(">II", pathlib.Path(f, args[1]).read_bytes()[16:24]) for f in (left, right)]
        check(f"size of {args[1]}", sizes[0] == sizes[1], sizes)
        check(f"{args[1]} holds a picture", len(set(frames.pixels(pathlib.Path(right, args[1]))[1])) > 50)
    if "--windows" in sys.argv:
        for args in (["show"], ["show", "--linked"], ["play", str(HERE / "demo/orbit.holo")]):
            check("window: " + " ".join(args), stays_open(CANDIDATE, right, args))
print(json.dumps({"checks": total, "different": differs}))
sys.exit(1 if differs else 0)
