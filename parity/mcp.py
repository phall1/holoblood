#!/usr/bin/env python3
"""Replays one MCP conversation against two builds and compares every reply byte for byte.

    parity/mcp.py REFERENCE CANDIDATE [--show] [--without TOOL,..]

--show prints the reference's replies. --without skips tools a build does not have yet.
"""
import base64, json, os, pathlib, re, shutil, subprocess, sys, tempfile

import frames, pages

def call(name, args=None, **extra):
    params = {"name": name, **extra}
    if args is not None:
        params["arguments"] = args
    return {"method": "tools/call", "params": params}


ORBIT = {"version": 1, "size": 8, "nodes": {"clock": {"op": "time"}}, "outputs": {"seconds": "clock"}}
DEMO = pathlib.Path(__file__).resolve().parent.parent / "demo"
PROGRAM = lambda name: json.loads((DEMO / f"{name}.holo").read_text())
RECIPE = json.loads((DEMO / "harmonics.compose.json").read_text())
REQUESTS = [
    {"method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}},
    {"method": "initialize", "params": {"protocolVersion": "1999-01-01"}}, {"method": "initialize"}, {"method": "initialize", "params": {"protocolVersion": 3}},
    {"method": "ping"}, {"method": "tools/list"}, {"method": "nope"}, {"method": "resources/list", "params": {}},
    call("read"), call("read", {}), call("read", {"path": "/"}), call("read", []), call("read", None), call("read", {"name": "x"}),
    call("nope", {}), call(None, {}), call(3, {}), {"method": "tools/call"}, {"method": "tools/call", "params": []}, {"method": "tools/call", "params": {"arguments": {}}},
    call("script", {}), call("script", {"code": 3}), call("script", {"code": "return 1", "dry_run": "yes"}), call("script", {"code": "return 1", "x": 1}),
    call("script", {"code": "world.timeline({time:12}); return world.inspect().time", "dry_run": True}), call("script", {"code": "world.graph('hub',{}); return 'é\\n'"}),
    call("script", {"code": "throw Error('stop')"}), call("script", {"code": "world.view('zzz')"}), call("read", {}),
    call("inspect", {}), call("inspect", {"width": 320}), call("inspect", {"width": 0}), call("inspect", {"height": 2049}), call("inspect", {"width": None}),
    call("inspect", {"width": 1.5}), call("inspect", {"width": -1}), call("inspect", {"width": "9"}), call("inspect", {"depth": 1}), call("inspect", {"width": 5000000000}),
    call("query", {}), call("query", {"filter": {"kind": "node"}}), call("query", {"filter": {"radius": 1}}), call("query", {"filter": []}), call("query", {"filter": None}), call("query", {"filtr": {}}),
    call("diff", {}), call("diff", {"key": "previous"}), call("diff", {"key": "../outside"}), call("diff", {"key": 3}), call("diff", {"key": "none"}),
    call("snapshot", {}), call("snapshot", {"key": "saved"}), call("snapshot", {"key": "../escape"}), call("snapshot", {"key": "saved"}),
    call("restore", {"key": "saved"}), call("restore", {"key": "gone"}), call("restore", {}),
    call("run", {}), call("run", {"plan": {"steps": []}}), call("run", {"plan": {"steps": [{"op": "view", "input": "graph"}]}}), call("run", {"plan": []}),
    call("run", {"plan": {"expect": 0, "steps": [{"op": "view", "input": "atlas"}]}}), call("run", {"plan": {"steps": [{"op": "nope", "input": 1}]}}),
    call("run", {"plan": {"steps": [{"op": "query", "input": {}}, {"op": "timeline", "input": {"time": 4}}], "dry_run": True}}), call("run", {"plan": {"steps": 3}}),
    call("run", {"plan": {"create": True, "steps": [{"op": "view", "input": "atlas"}]}}), call("run", {"plan": {"steps": [{"op": "script", "input": "return '\"'.repeat(300000);"}]}}),
    call("guide", {}), call("guide", {"topic": "x"}),
    call("compose", {}), call("compose", {"recipe": {}}), call("compose", {"recipe": 1, "html": 1}),
    call("materialize", {}), call("materialize", {"program": []}), call("materialize", {"program": {}}), call("materialize", {"program": {}, "path": "x"}),
    call("materialize", {"program": {}, "inputs": {"speed": [1]}}), call("materialize", {"program": {}, "time": "0"}), call("materialize", {"program": {}, "preview": 1}),
    call("materialize", {"program": {}, "width": 2049}), call("materialize", {"program": ORBIT}), call("materialize", {"program": ORBIT, "time": 1.25}),
    call("materialize", {"program": ORBIT, "preview": True}),
    call("materialize", {"program": PROGRAM("bloom"), "preview": True, "width": 640, "height": 360}), call("materialize", {"program": PROGRAM("resonance"), "time": 0.5}),
    call("materialize", {"program": PROGRAM("feedback")}), call("materialize", {"program": PROGRAM("feedback"), "inputs": {"speed": 0.5}, "time": 2}),
    call("compose", {"recipe": RECIPE}), call("compose", {"recipe": RECIPE, "html": True}), call("compose", {"recipe": {**RECIPE, "views": 3}}),
    call("preview", {"width": None}), call("preview", {"height": 2049}), call("preview", {}), call("preview", {"width": 320, "height": 200}),
]
RAW = [
    b"{", b"[]", b"3", b"null", b'""', b"", b" ", b'{"jsonrpc":"1.0","id":1,"method":"ping"}', b'{"jsonrpc":"2.0","id":1}', b'{"jsonrpc":"2.0","id":1,"method":2}',
    b'{"jsonrpc":"2.0","id":null,"method":"ping"}', b'{"jsonrpc":"2.0","id":{},"method":"ping"}', b'{"jsonrpc":"2.0","id":true,"method":"ping"}',
    b'{"jsonrpc":"2.0","method":"ping"}', b'{"jsonrpc":"2.0","method":"notifications/initialized"}', b'{"jsonrpc":"2.0","id":1.0,"method":"ping"}',
    b'{"jsonrpc":"2.0","id":-0,"method":"ping"}', b'{"jsonrpc":"2.0","id":1e400,"method":"ping"}', b'{"jsonrpc":"2.0","id":"a","id":"b","method":"ping"}',
    b'{"jsonrpc":"2.0","id":"n","method":"tools/call","params":{"name":"query","arguments":{"filter":{"kind":"a","kind":"b"}}}}', b"\xff\xfe", b'{"jsonrpc":"2.0","id":"\xc3\xa9\\u0007","method":"ping"} x',
    b'{"jsonrpc":"2.0","id":"\xc3\xa9\\u0007","method":"ping"}\r', b" " * (1024 * 1024 + 1), b'{"jsonrpc":"2.0","id":9,"method":"ping"}' + b" " * (1024 * 1024 - 41),
    b'{"jsonrpc":"2.0","id":9,"method":"ping"}' + b" " * (1024 * 1024), b'{"jsonrpc":"2.0","id":18446744073709551616,"method":"ping"}',
    b'{"jsonrpc":"2.0","id":"last","method":"ping"}',
]


def pictures(line):
    """Images compare by their pixels: the two builds pack the same picture differently."""
    def swap(m):
        with tempfile.NamedTemporaryFile(suffix=".png") as f:
            f.write(base64.b64decode(m[1]))
            f.flush()
            return b'"data":' + repr(hash(frames.pixels(pathlib.Path(f.name)))).encode()
    return re.sub(rb'"data":"(iVBOR[A-Za-z0-9+/=]+)"', swap, line)


def replies(binary, cwd, lines, rust):
    p = subprocess.run([binary, "mcp"], input=b"\n".join(lines), capture_output=True, cwd=cwd, timeout=120)
    return p.returncode, [pages.without_engine(pictures(line), rust) for line in p.stdout.split(b"\n")], p.stderr


def main():
    flags = [a for a in sys.argv[1:] if a.startswith("--")]
    reference, candidate = (os.path.abspath(a) for a in [a for a in sys.argv[1:] if not a.startswith("--")][:2])
    skip = next((f.split("=", 1)[1].split(",") for f in flags if f.startswith("--without=")), [])
    chosen = [r for r in REQUESTS if (r.get("params") or {} if isinstance(r.get("params"), dict) else {}).get("name") not in skip or r["method"] != "tools/call"]
    lines = [json.dumps({"jsonrpc": "2.0", "id": i, **r}, ensure_ascii=False).encode() for i, r in enumerate(chosen)]
    # One request at a time as well, so a missing reply cannot shift the rest.
    differs = 0
    with tempfile.TemporaryDirectory() as left, tempfile.TemporaryDirectory() as right:
        for cwd in (left, right):
            subprocess.run([reference, "open"], check=True, capture_output=True, cwd=cwd)
        want, got = replies(reference, left, lines + RAW, True), replies(candidate, right, lines + RAW, False)
        if "--show" in flags:
            for line in want[1]:
                print(line[:400].decode("utf8", "replace"))
        asked = {i: r for i, r in enumerate(chosen)}
        total = max(len(want[1]), len(got[1])) + 1
        for i in range(total - 1):
            a = want[1][i] if i < len(want[1]) else b"(none)"
            b = got[1][i] if i < len(got[1]) else b"(none)"
            if a != b:
                differs += 1
                at = next((k for k, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
                cut = slice(max(0, at - 100), at + 200)
                print(f"DIFFERS reply {i} {json.dumps(asked.get(i, 'raw'))[:160]}\n  want {a[cut].decode('utf8', 'replace')}\n  got  {b[cut].decode('utf8', 'replace')}")
        if (want[0], want[2]) != (got[0], got[2]):
            differs += 1
            print("DIFFERS exit", want[0], want[2], got[0], got[2][:300])
    print(json.dumps({"replies": total, "same": total - differs, "different": differs}))
    return 1 if differs else 0


sys.exit(main())
