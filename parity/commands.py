#!/usr/bin/env python3
"""Runs a list of `holo` commands in two builds, each on its own copy of the same sessions, and
compares output, errors, exit codes and the session files they leave.

    parity/commands.py REFERENCE CANDIDATE [GROUP..]
"""
import frames, pages
import base64, json, os, pathlib, re, shutil, struct, subprocess, sys, tempfile, zlib

HERE = pathlib.Path(__file__).resolve().parent.parent
TIMED = re.compile(r'"aggregation_seconds":[0-9.e-]+')


# A step that gives both builds the reference build's demo, whose own maths differ in last digits.
SEED = object()


def baku(revision, objects, mesh=True, **more):
    """One Baku packet: a length, a JSON header, then the meshes (here one triangle)."""
    triangle = struct.pack("<II9f", 3, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0) + bytes(36) + struct.pack("<3I", 0, 1, 2) + b"\7"
    head = {"schema": "baku.scene-delta/1", "revision": revision, "frame": 12, "meshes": [{"mesh_hash": "abc", "bytes": len(triangle)}] if mesh else [], "objects": objects, **more}
    text = json.dumps(head).encode()
    return struct.pack(">I", len(text)) + text + (triangle if mesh else b"")


def plane(name="Test plane", **more):
    return {"mesh_hash": "abc", "name": name, "visible": True, "matrix_world": [2, 0, 0, 0, 0, 3, 0, 0, 0, 0, 1, 0, 1, 2, 3, 1], "material_rgba": [1, 0.2, 0, 1], **more}


def step(*args, stdin=b""):
    return list(args), stdin.encode() if isinstance(stdin, str) else stdin


def groups():
    pairs = struct.pack("<6f", 0, 0, -122.4, 37.8, 179.99, -89.5)
    quakes = (HERE / "demo/quakes.geojson").read_text()
    script = "world.globe('a',{size:2}); world.graph('b',{links:['a'],position:[1,0,0]}); world.view('graph'); return 1"
    point = '{"type":"FeatureCollection","features":[{"type":"Feature","id":"p","properties":{"name":"P"},"geometry":{"type":"Point","coordinates":[10,20]}}]}'
    return {
        "sessions": [
            step("list"), step("open"), step("open"), step("list"), step("-s", "two", "open"), step("list"),
            step("export"), step("snapshot", "first"), step("script", "-", stdin=script), step("snapshot", "first"),
            step("snapshot", "bad/key"), step("restore", "first"), step("restore", "missing"), step("restore"),
            step("branch", "copy"), step("branch", "copy"), step("branch", "old", "--from", "first"), step("branch", "x", "--from", "nope"),
            step("-s", "copy", "export"), step("-s", "ghost", "export"), step("-s", "bad/name", "open"), step("-s", "..", "open"),
            step("watch", "--once"), step("timeline", "--time", "-3.5", "--speed", "2"), step("timeline", "--time=1e300"), step("timeline"),
            step("timeline", "--time", "nan"), step("import", "-", stdin="{}"), step("import", "-", stdin="{"), step("import", "missing.json"),
            step("-s", "imported", "import", "-", stdin='{"format":"holorune.world/1","world":{"entities":{"a":{"kind":"node"}}}}'),
            step("-s", "imported", "export"), step("-s", "bad", "import", "-", stdin='{"format":"holorune.world/1","world":{"entities":{"a":{"kind":"x"}}}}'),
            step("-s", "nul", "import", "-", stdin='{"format":"holorune.world/1"}'), step("list"),
        ],
        "script": [
            step("open"), step("script", "-", "--dry-run", stdin=script), step("export"), step("script", stdin=script), step("export"),
            step("script", "nofile.js"), step("script", stdin="return 1"), step("script", stdin="throw Error('x')"), step("script", stdin=b"\xff"),
        ],
        "demo": [step("demo"), step("export"), step("demo"), step("-s", "n", "demo", "--nodes", "1500000"), step("-s", "n", "locate", "7"),
                 step("-s", "n", "locate", "1500000"), step("-s", "n", "cell", "-122.4", "37.7"), step("-s", "s", "demo", "--nodes", "1000", "--seed", "7"),
                 step("-s", "s", "locate", "999"), step("-s", "z", "demo", "--nodes", "0"), step("locate", "1"), step("cell", "0", "0"),
                 step("-s", "n", "cell", "181", "0"), step("-s", "s", "script", stdin="return [world.inspect().density, world.cell(0,0)]")],
        "feed": [
            step("open"), step("ingest", stdin=quakes), step("export"), step("ingest", stdin=point), step("ingest", stdin="{}"),
            step("ingest", stdin="["), step("ingest", stdin='{"type":"Nope"}'), step("stream", stdin=point + "\n" + point + "\n{\n" + point),
            step("stream", stdin=""), step("stream", stdin="\n"), step("export"),
        ],
        "density": [
            step("-s", "a", "density", "--source", "test", stdin="0,0\n10.5, 20\n-180,-90\n180,90"), step("-s", "a", "cell", "0", "0"), step("-s", "a", "export"),
            step("-s", "b", "density", "--source", "t", "--binary", stdin=pairs), step("-s", "b", "cell", "-122.4", "37.8"),
            step("-s", "c", "density", "--source", "t", "--binary", stdin=pairs[:-3]), step("-s", "c", "density", "--source", "t", stdin=""),
            *[step("-s", "c", "density", "--source", "t", stdin=row) for row in
              ["1", "a,b", "1,", ",1", "200,0", "nan,0", "inf,0", "0x1,0", "1_0,0", " +1 , .5 \n", "1.,2.", "1e1,1E1", "0,0\n\n", "x" * 300, "1,2,3"]],
            step("-s", "d", "density", "--source", " ", stdin="0,0"), step("-s", "d", "density", "--source", "t", "--status", "maybe", stdin="0,0"),
            step("-s", "d", "density", "nofile", "--source", "t"), step("list"),
        ],
        "analysis": [
            SEED, step("inspect"), step("inspect", "--width", "320", "--height", "200", "--time", "3.5"), step("inspect", "--width", "0"),
            step("inspect", "--width", "8192", "--height", "8192"), step("inspect", "--time=-2"), step("query"), step("query", '{"kind":"node"}'), step("query", '{"status":"observed","limit":3}'),
            step("query", "{"), step("query", '{"radius":1}'), step("query", "[]"), step("measure", "city.sfo", "city.nyc"), step("measure", "city.sfo", "nope"),
            step("diff"), step("timeline", "--time", "9"), step("diff"), step("diff", "nope"), step("snapshot", "k"),
            step("script", stdin="world.remove('earth'); world.patch('city.sfo',{label:'x'}); return world.measure('city.sfo','city.nyc')"), step("diff", "k"),
            step("script", stdin="return [world.query({kind:'node'}).count, world.path({from:'city.sfo'})]"), step("script", stdin="world.path({from:'nope'})"),
            step("script", stdin="world.query({nope:1})"), step("script", stdin="world.measure('city.sfo','')"),
            step("explode", "1.5"), step("slice", "x", "-0.5", "0.5"), step("slice", "q", "0", "1"), step("slice", "x", "1", "0"), step("explode", "nan"),
            step("layout"), step("export"), step("layout", "--planar", "--steps", "12"), step("export"), step("layout", "--steps", "0"), step("layout", "--steps", "100000"),
        ],
        "run": [
            step("run", "-", stdin='{"create":true,"steps":[{"op":"view","input":"graph"}]}'), step("run", stdin='{"create":true,"steps":[{"op":"view","input":"graph"}]}'),
            step("run", stdin='{"steps":[{"op":"script","input":"world.graph(\'a\',{}); world.graph(\'b\',{links:[\'a\']}); return 1.0"},{"op":"query","input":{"kind":"node"}},{"op":"path","input":{"from":"b","to":"a"}},{"op":"measure","input":{"a":"a","b":"b"}},{"op":"layout","input":{"steps":5}},{"op":"timeline","input":{"time":4}},{"op":"timeline","input":{"time":5,"speed":2}},{"op":"timeline","input":{"time":6,"speed":null}},{"op":"style","input":{"preset":"paper"}}]}'),
            step("export"), step("diff"), step("run", stdin='{"dry_run":true,"steps":[{"op":"layout","input":{"steps":5,"planar":true}}]}'), step("export"),
            step("run", stdin='{"expect":9,"steps":[{"op":"view","input":"graph"}]}'), step("run", stdin='{"expect":1,"steps":[{"op":"timeline","input":{"time":9}},{"op":"view","input":"bad"}]}'),
            *[step("run", stdin=text) for text in [
                "", "{", "[]", "3", "{}", '{"steps":[]}', '{"steps":3}', '{"steps":[1]}', '{"steps":[{}]}', '{"steps":[{"op":"view"}]}', '{"steps":[{"input":1}]}',
                '{"steps":[{"op":3,"input":1}]}', '{"steps":[{"op":"nope","input":1}]}', '{"steps":[{"op":"view","input":1}]}', '{"steps":[{"op":"view","input":"graph","x":1}]}',
                '{"steps":[{"op":"layout","input":[1,true]}]}', '{"steps":[{"op":"layout","input":{}}]}', '{"steps":[{"op":"layout","input":{"steps":-1}}]}',
                '{"steps":[{"op":"layout","input":{"steps":2,"x":1}}]}', '{"steps":[{"op":"measure","input":{"a":"a"}}]}', '{"steps":[{"op":"measure","input":{"a":"a","b":3}}]}',
                '{"steps":[{"op":"timeline","input":{"speed":1}}]}', '{"steps":[{"op":"timeline","input":{"time":"x"}}]}', '{"steps":[{"op":"timeline","input":{"time":1,"time":2}}]}',
                '{"steps":[{"op":"script","input":3}]}', '{"steps":[{"op":"script","input":"throw Error(1)"}]}', '{"steps":[{"op":"query","input":{"x":1}}]}', '{"steps":[{"op":"ingest","input":{}}]}',
                '{"steps":[{"op":"style","input":{"x":1}}]}', '{"steps":[{"op":"path","input":{"from":"zz"}}]}', '{"steps":[{"op":"maritime","input":{}}]}',
                '{"create":1,"steps":[]}', '{"dry_run":null,"steps":[]}', '{"expect":null,"steps":[]}', '{"expect":-1,"steps":[]}', '{"expect":1.5,"steps":[]}', '{"x":1,"steps":[]}',
                '{"create":true,"expect":1,"steps":[{"op":"view","input":"graph"}]}', json.dumps({"steps": [{"op": "view", "input": "graph"}] * 65}), json.dumps({"steps": [{"op": "view", "input": "graph"}] * 64}),
            ]],
            step("run", "--stream", stdin='{"steps":[{"op":"view","input":"atlas"}]}\n{"steps":[{"op":"timeline","input":{"time":1}}]}\n{\n{"steps":[{"op":"timeline","input":{"time":2}}]}'), step("export"),
            step("run", "--maritime", str(HERE / "maritime/data"), stdin='{"dry_run":true,"steps":[{"op":"query","input":{"kind":"node","limit":2}}]}'), step("run", "--maritime", "nowhere", stdin='{"steps":[]}'), step("run", "nofile.json"),
        ],
        "frames": [
            step("open"), step("frames", "seq", "--times", "0,-1.5,3", "--width", "64", "--height", "40", "--clean"), step("frames", "seq", "--times", "0"),
            step("frames", "a", "--times", "1e14"), step("frames", "b", "--times", "0", "--width", "0"), step("frames", "c", "--times", ",".join(["0"] * 40), "--width", "4096", "--height", "4096"),
            step("frames", "no/where", "--times", "0", "--width", "8", "--height", "8"), step("frames", "d"), step("describe", "nope"), step("describe", "script"),
            step("describe", "entity"), step("describe", "observe"), step("search", "Skyline"), step("search", "zzzz"), step("search", "TERRAIN import"),
        ],
        "bindings": [
            step("open"), step("script", str(HERE / "demo/charts.js")), step("export"), step("script", str(HERE / "demo/charts.js")), step("export"),
            *[step("script", stdin=code) for code in [
                "world.chart('', {})", "world.chart(3, {})", "world.chart('c', {})", "world.chart('c', {kind:'sparkline',source:'s',status:'observed',values:[1,2,3]}); return world.get('c:plot')",
                "world.graph('a',{position:[0,0,1],links:['b'],data:{geo:true,edges:[{to:'b',source:'provider'}]}}); world.graph('b',{position:[1,0,0]}); const p=world.path({from:'a',to:'b'}); const n=world.nearby({lon:0,lat:0}); world.remove('b'); const c=world.volume({id:'bins',cell:0.1}).samples; return [p.path.hops,n.hits[0].id,world.path({from:'a'}).neighbors.length,c]",
                "return world.nearby({lon:0,lat:0,radius_km:9000,limit:3})", "world.nearby({lon:500,lat:0})", "world.nearby(3)", "world.volume({id:'v',cell:0})", "world.volume({})",
                "return world.terrain({id:'hill',source:'survey A',datum:'EGM96',status:'observed',lon:[-1,0,1],lat:[1,0],heights_m:[[10,20,null],[0,-1,5]],exaggeration:1})", "world.terrain({id:'x'})", "return world.get('hill')",
                "return world.project({axes:['observed_at','confidence']})", "world.graph('q',{observed_at:3,confidence:0.4}); return world.project({axes:['observed_at',{field:'confidence',domain:[0,1]}]})", "world.project([])", "world.project({preset:'zzz'})",
            ]],
            step("export"),
            step("run", stdin=json.dumps({"steps": [{"op": "nearby", "input": {"lon": 0, "lat": 0}}, {"op": "volume", "input": {"id": "vv", "cell": 0.5}}, {"op": "project", "input": {"axes": ["observed_at", "confidence"]}}]})),
            step("run", stdin='{"steps":[{"op":"project","input":[]}]}'), step("run", stdin='{"steps":[{"op":"nearby","input":[]}]}'), step("run", stdin='{"steps":[{"op":"terrain","input":3}]}'),
            step("render", "x.png", "--width", "0"), step("render", "x.png", "--width", "9000"),
        ],
        "evidence": evidence_steps(),
        "usage": [
            step(), step("bogus"), step("cell", "1"), step("layout", "--steps", "x"), step("cell", "a", "b"), step("--bogus"), step("demo", "--seed", "3"),
            step("run", "a", "--stream"), step("slice", "x", "-1", "2", "3"), step("render"), step("layout", "--steps"), step("-V"), step("--version"),
            step("--root", "", "list"), step("--root=", "list"), step("render", ""), step("frames", "", "--times", "0"), step("run", "--maritime", ""), step("compare", "", "-o", "a"), step("compare", "a", "-o", ""),
            step("eval", ""), step("eval", "--png", ""), step("compose", ""), step("compose", "-", "--out="), step("import", ""), step("density", "", "--source", "x"), step("play", ""), step("capture", ""), step("-s", "", "open"),
            *[step("eval", str(HERE / "demo/orbit.holo"), "--inputs", text) for text in ["[]", '{"a":[1]}', "{", "", '{"a":1,"a":2}', '{"a":1}']], step("play", "x", "--inputs", "[]"),
        ],
    }


def evidence_steps():
    data, aral, vessel = str(HERE / "maritime/data"), str(HERE / "vision/examples/aral/result"), "imo:9144782"
    add = {"action": "add", "case": "audit", "id": "h1", "kind": "hypothesis", "text": "Registry link is current", "source": "analyst", "reference": "row 24076", "at": 1800000000, "supports": [vessel]}
    review = {"action": "review", "case": "audit", "id": "h1", "decision": "disputed", "text": "Requires corroboration", "source": "editor", "at": 1800000001}
    requests = [add, add, {**add, "id": "h2", "competes": ["h1"], "kind": "claim"}, {**add, "id": "h3", "supports": ["nope"]}, {**add, "id": "bad id"}, {**add, "x": 1},
                {"action": "report", "case": "audit"}, review, {**review, "at": 5}, {**review, "id": "nope"}, {**review, "decision": "certain"},
                {"action": "report", "case": "audit"}, {"action": "report", "case": "none"}, {"action": "nope"}, {}, 3]
    plan = lambda op, value: step("run", stdin=json.dumps({"steps": [{"op": op, "input": value}]}))
    script = lambda value: step("script", stdin=f"return world.case({json.dumps(value)})")
    paths = ["--from", "designation:RUS2187", "--to", "company:56398"]
    return [
        step("run", "--maritime", data, stdin='{"create":true,"steps":[{"op":"path","input":{"from":"imo:9144782","max_hops":2}},{"op":"view","input":"graph"}]}'),
        step("run", "--maritime", data, stdin='{"dry_run":true,"steps":[{"op":"query","input":{"kind":"node","limit":2}}]}'), step("run", "--maritime", "nowhere", stdin='{"steps":[{"op":"view","input":"graph"}]}'),
        step("run", "--stream", "--maritime", data, stdin='{"steps":[{"op":"view","input":"atlas"}]}\n{"steps":[{"op":"view","input":"graph"}]}'), step("export"),
        *[plan("case", r) for r in requests], step("export"), step("restore"), *[script(r) for r in requests], step("export"), step("script", stdin="world.case()"), step("inspect"),
        step("script", stdin="world.graph('big', {data:{v:[9e15-1, 9e15, -9e15, 1e16, 2**53, 1e21, {n:-1e16}]}, observed_at: 1e16})"), step("export"),
        step("observe", "--data", data), step("observe", "--data", data, "-o", "page.html"), step("observe", "--data", data, "-o", "page.html"), step("observe", "--data", data, "--out", "off.html", "--offline", "--proximity", *paths),
        step("observe", "--data", data, *paths), step("observe", "--data", data, *paths, "--exclude", "registry"), step("observe", "--data", data, *paths, "--exclude", "registry,sanctions"), step("observe", "--data", data, *paths, "--exclude", "registry", "--exclude", "sanctions"),
        step("observe", "--data", data, "--from", vessel, "--at", "1766000000", "--known-at", "1800000000", "--include-regimes"), step("observe", "--data", data, "--from", vessel, "--at=-5"), step("observe", "--data", data, "--from", "nope"),
        step("observe"), step("observe", "--data", "nowhere"), step("observe", "--data="), step("observe", "--data", ""), step("observe", "--to", "x"), step("observe", "--offline"), step("observe", "--exclude", "ports"), step("observe", "--exclude", "registry,"), step("observe", "--at", "1.5"),
        step("compare", aral, "-o", "a.html"), step("compare", aral, "-o", "a.html"), step("compare", aral, "--out", "b.html", "--title", "A </script> é", "--before", "2000", "--after=", "--credit", "NASA"), step("compare", "nowhere", "-o", "c.html"), step("compare", aral), step("compare", "-o", "c.html"),
        step("-s", "room", "open"), step("-s", "room", "baku", "--stream", "scene", stdin=baku(1, [plane()]) + baku(2, [plane("Other")], mesh=False) + baku(3, [], mesh=False, removed=["Test plane"])), step("-s", "room", "export"),
        step("-s", "room", "baku", "--stream", "scene", stdin=baku(1, [plane()]) + baku(3, [], mesh=False)), step("-s", "room", "baku", "--stream", "scene", stdin=baku(1, [plane()])[:-4]), step("-s", "room", "baku", "--stream", "../bad"),
        step("-s", "room", "baku", "one"), step("-s", "room", "export"), step("-s", "room", "baku", "gone"), step("-s", "room", "baku", "../bad"), step("-s", "none", "baku", "one"), step("baku"),
        step("eval", str(HERE / "demo/orbit.holo"), "--time", "1"), step("eval", str(HERE / "demo/orbit.holo"), "--png", "o.png"), step("compose", str(HERE / "demo/harmonics.compose.json"), "-o", "h.html"), step("live", stdin='{"op":"guide"}\n{'),
    ]


def plain_grid(text):
    """Deflate output may differ between compressors; the counts it holds may not."""
    def swap(m):
        try:
            return b'"grid":"' + zlib.decompress(base64.b64decode(m[1])).hex().encode()[:64] + str(hash(zlib.decompress(base64.b64decode(m[1])))).encode() + b'"'
        except (ValueError, zlib.error):
            return m[0]
    return re.sub(rb'"grid":"([A-Za-z0-9+/=]{100,})"', swap, text)


def files(root, rust):
    out = {}
    for path in sorted(pathlib.Path(root).rglob("*")):
        if path.is_file():
            out[str(path.relative_to(root))] = frames.pixels(path) if path.suffix == ".png" else pages.without_engine(plain_grid(path.read_bytes()), rust)
    return out


def stand_in(folder):
    """A `ba` that replays one packet for the session `one`, so no real Baku session is touched."""
    pathlib.Path(folder, "packet").write_bytes(baku(1, [plane()]))
    program = pathlib.Path(folder, "ba")
    program.write_text(f'#!/bin/sh\n[ "$3" = one ] || {{ echo "no session $3" >&2; exit 3; }}\ncat "{folder}/packet"\n')
    program.chmod(0o755)
    return {**os.environ, "PATH": f"{folder}:{os.environ['PATH']}"}


def run(binary, cwd, args, stdin, env, rust):
    p = subprocess.run([binary, *args], input=stdin, capture_output=True, cwd=cwd, timeout=120, env=env)
    return p.returncode, TIMED.sub('"aggregation_seconds":0', pages.without_engine(plain_grid(p.stdout), rust).decode("utf8", "replace")), p.stderr.decode("utf8", "replace")


def seed(reference, left, right):
    subprocess.run([reference, "demo"], check=True, capture_output=True, cwd=left)
    shutil.copytree(f"{left}/.holorune", f"{right}/.holorune")


def clip(text, other):
    at = next((i for i, (a, b) in enumerate(zip(text, other)) if a != b), min(len(text), len(other)))
    return ("..." if at > 80 else "") + text[max(0, at - 80):at + 240]


def main():
    reference, candidate = (os.path.abspath(p) for p in sys.argv[1:3])
    chosen = sys.argv[3:]
    total = differs = 0
    for name, steps in groups().items():
        if chosen and name not in chosen:
            continue
        with tempfile.TemporaryDirectory() as left, tempfile.TemporaryDirectory() as right, tempfile.TemporaryDirectory() as tools:
            env = stand_in(tools)
            for one in steps:
                if one is SEED:
                    seed(reference, left, right)
                    continue
                args, stdin = one
                total += 1
                want, got = run(reference, left, args, stdin, env, True), run(candidate, right, args, stdin, env, False)
                # Usage text is each parser's own; the exit code and the stream it goes to are not.
                if want[0] == 2 and got[0] == 2 and not want[1] and not got[1]:
                    continue
                if want != got:
                    differs += 1
                    a, b = want[1] + want[2], got[1] + got[2]
                    print(f"DIFFERS {name}: {' '.join(args)}\n  want {want[0]} {clip(a, b)}\n  got  {got[0]} {clip(b, a)}")
            a, b = files(left, True), files(right, False)
            total += 1
            if a != b:
                differs += 1
                print(f"DIFFERS {name}: session files", sorted(k for k in a.keys() | b.keys() if a.get(k) != b.get(k)))
    print(json.dumps({"steps": total, "same": total - differs, "different": differs}))
    return 1 if differs else 0


sys.exit(main())
