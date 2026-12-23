#!/usr/bin/env python3
"""Compares the PNG frames two holo binaries draw of the same sessions.

usage: parity/frames.py REFERENCE CANDIDATE
Sessions are made by the reference. A frame passes when every decoded pixel is the same.
"""
import multiprocessing, pathlib, struct, subprocess, sys, tempfile, zlib

HERE = pathlib.Path(__file__).resolve().parent.parent
SCRIPTS = ["charts", "bridge", "assembly", "field", "bubble-sort", "graph", "investigation", "morph", "vortex", "ncsx"]
ON_DEMO = ["field", "graph", "investigation"]
WORLDS = {
    "empty": "",
    "nodes": "world.graph('a',{label:'Alpha',position:[0,0,0],links:['b']});world.graph('b',{label:'B\u00e9ta \u4e2d',position:[3,1,0]});world.select('a');world.view('graph')",
    "atlas": "world.globe('paris',{label:'Paris',position:[2.35,48.85,0],data:{geo:true}});world.view('atlas')",
}
SIZES = [("320", "200"), ("801", "601")]


def pixels(path):
    """RGBA bytes: the candidate stores an image with no transparency as RGB."""
    data, at, body, size, deep = path.read_bytes(), 8, b"", None, 4
    while at < len(data):
        n, kind = struct.unpack(">I4s", data[at:at + 8])
        if kind == b"IHDR": size, deep = struct.unpack(">II", data[at + 8:at + 16]), {2: 3, 6: 4}[data[at + 17]]
        if kind == b"IDAT": body += data[at + 8:at + 8 + n]
        at += 12 + n
    raw, (w, h), out = zlib.decompress(body), size, bytearray()
    line, last = w * deep, bytes(w * deep + deep)
    for y in range(h):
        kind, row = raw[y * (line + 1)], bytearray(deep) + raw[y * (line + 1) + 1:(y + 1) * (line + 1)]
        if kind == 1:
            for i in range(deep, line + deep): row[i] = (row[i] + row[i - deep]) & 255
        elif kind == 2:
            for i in range(deep, line + deep): row[i] = (row[i] + last[i]) & 255
        elif kind == 3:
            for i in range(deep, line + deep): row[i] = (row[i] + (row[i - deep] + last[i]) // 2) & 255
        elif kind == 4:
            for i in range(deep, line + deep):
                l, u, c = row[i - deep], last[i], last[i - deep]
                pl, pu, pc = abs(u - c), abs(l - c), abs(l + u - 2 * c)
                row[i] = (row[i] + (l if pl <= pu and pl <= pc else u if pu <= pc else c)) & 255
        last = row
        if deep == 4: out += row[4:]
        else:
            wide = bytearray(b"\xff" * (w * 4))
            for k in range(3): wide[k::4] = row[3 + k::3]
            out += wide
    return size, bytes(out)


def frame(job):
    ref, cand, root, name, w, h, clean = job
    label = f"{name} {w}x{h} {'clean' if clean else 'labels'}"
    with tempfile.TemporaryDirectory() as tmp:
        shots = [pathlib.Path(tmp) / "a.png", pathlib.Path(tmp) / "b.png"]
        for binary, shot in zip((ref, cand), shots):
            made = subprocess.run([binary, "--root", root, "-s", name, "render", str(shot), "--width", w, "--height", h, *clean], capture_output=True)
            if made.returncode: return 0, f"FAILED {label}: {made.stderr.decode()[:200]}"
        (sa, a), (sb, b) = map(pixels, shots)
    if sa != sb: return 0, f"DIFFERS {label}: size {sa} {sb}"
    if a == b: return 1, None
    off = [abs(p - q) for p, q in zip(a, b)]
    return 0, f"DIFFERS {label}: up to {max(off)} of 255, {sum(1 for d in off if d)} of {len(off)} channels"


def main():
    ref, cand = (str(pathlib.Path(p).resolve()) for p in sys.argv[1:3])
    with tempfile.TemporaryDirectory() as tmp:
        root = str(pathlib.Path(tmp) / "r")
        run = lambda *a, **k: subprocess.run([ref, "--root", root, *a], capture_output=True, **k)
        run("-s", "demo", "demo")
        for name in ON_DEMO: run("-s", name, "demo")
        names = ["demo"]
        for name, code in [(s, (HERE / f"demo/{s}.js").read_text()) for s in SCRIPTS] + list(WORLDS.items()):
            if name not in ON_DEMO: run("-s", name, "open")
            made = run("-s", name, "script", "-", input=(code or "return 1").encode())
            if made.returncode: print("skipped", name, made.stderr.decode()[:160].strip()); continue
            names.append(name)
        jobs = [(ref, cand, root, n, w, h, c) for n in names for w, h in SIZES for c in ([], ["--clean"])]
        with multiprocessing.Pool(5) as pool:
            done = pool.map(frame, jobs, chunksize=1)
    for _, note in done:
        if note: print(note)
    print({"frames": len(done), "same pixels": sum(n for n, _ in done)})


if __name__ == "__main__": main()
