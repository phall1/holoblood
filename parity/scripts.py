#!/usr/bin/env python3
"""Runs the same programs through two `holo` builds and compares output, errors and exit codes.

    parity/scripts.py REFERENCE CANDIDATE
"""
import json, pathlib, subprocess, sys, tempfile

PROGRAMS = {
    "error": 'throw Error("stop")',
    "error-line-3": '\n\n   throw new RangeError("deep")',
    "missing-method": "world.nope()",
    "arity": "world.get()",
    "arity-many": "world.get(1,2,3)",
    "host-error": 'let a = 1;\n  world.patch("x",{})',
    "syntax": "let x = ;",
    "syntax-2": "let a = 1;\nlet b = {;\n",
    "function-result": "return world.cell",
    "json": "return {m:1.0,z:-0,big:1e21,d:new Date(0),s:new Set([1]),mm:new Map([[1,2]]),n:NaN,b:9e15,c:9007199254740993,e:1.5e-7,u:undefined,f(){}}",
    "keys": "return Object.keys(world)",
    "typeof": "return [typeof world, typeof world.nope, typeof world.get, String(world.get), world.get.name, world.get.length]",
    "shadow": "const world = 3; return world",
    "shadow-let": "let get = 1, w = 2; return get + w",
    "fetch": 'fetch("https://example.invalid")',
    "require": 'require("fs")',
    "steps": "while (true) {}",
    "array-limit": "return new Array(500001)",
    "result-limit": 'return "x".repeat(4 * 1024 * 1024)',
    "result-fits": 'return "x".repeat(4 * 1024 * 1024 - 2).length',
    "throw-number": "throw 5",
    "throw-object": "throw {a:1}",
    "stack": "function f() { return f() } f()",
    "caught": "try { world.get('') } catch (e) { return [e.name, e.message, e instanceof TypeError] }",
    "caught-stack-line-1": "try { world.get('') } catch (e) { return e.stack }",
    "caught-stack-line-2": "try {\n world.get('') } catch (e) { return e.stack }",
    "bigint": 'world.put("a", 10n)',
    "promise": 'world.put("a", Promise.resolve(1))',
    "function": 'world.put("a", () => 1)',
    "bigint-result": "return 10n",
    "circular": "let a = {}; a.a = a; return a",
    "circular-arg": 'let a = {}; a.a = a; world.put("a", a)',
    "await": "return await Promise.resolve(4)",
    "rejected": 'await Promise.reject(new Error("late"))',
    "entity-data": 'world.put("a",{kind:"node",data:{d:new Date(0),s:new Set([1]),u:undefined,z:-0}}); return world.get("a")',
    "unknown-field": "world.put('a', {kind:'node'});\nworld.patch('a', {siz: 2});",
    "bad-kind": "world.put('a', {kind:'nope'})",
    "bad-size": "world.put('a', {kind:'node', size:-1})",
    "bad-color": "world.put('a', {kind:'node', color:'red'})",
    "bad-position": "world.put('a', {kind:'node', position:[1,2]})",
    "string-fields": "world.put('a', 'text')",
    "patch-list": "world.put('a', {kind:'node'}); world.patch('a', [1])",
    "camera": "world.camera({yaw:1, distance:3}); return world.inspect().camera",
    "camera-bad": "world.camera({yow:1})",
    "camera-null": "world.camera(null)",
    "timeline": "return [world.timeline({time:8,speed:2}), world.timeline({time:9})]",
    "timeline-bad": "world.timeline({revision:1})",
    "timeline-text": "world.timeline({time:'x'})",
    "select": "world.put('a',{kind:'node'}); return [world.select('a'), world.select(null)]",
    "select-bad": "world.select(3)",
    "select-missing": "world.select('ghost')",
    "view": "return world.view('graph')",
    "view-bad": "world.view('nope')",
    "view-number": "world.view(3)",
    "remove": "world.graph('a',{}); world.graph('b',{links:['a'],data:{edges:[{to:'a'},{to:'c'},3]}}); world.select('a'); return [world.remove('a'), world.remove('a'), world.entities(), world.inspect()]",
    "style": "return world.style({background:'#112233'})",
    "style-bad": "world.style({nope:1})",
    "cell-none": "world.cell(0,0)",
    "cell-text": "world.cell('a',0)",
    "budget": "const s = 'x'.repeat(1024*1024); for (let i = 0; i < 20; i++) world.put('a', {kind:'node', label:s})",
    "unicode": "world.put('é✓',{kind:'node',label:'日本\\u2028\\u0007\"'}); return world.entities()",
    "surrogate": "return '\\ud800'",
    "numbers": "return [0.1+0.2, 1/3, 1e300*10, -1e-7, 123456789012345680000, 5e-324, 1.7976931348623157e308]",
    "console": "console.log('hidden'); return 1",
    "random": "return typeof Math.random()",
    "empty": "",
    "null": "return null",
    "typed-marker": "return {__ps_typed:['a']}",
    "source-limit": "//" + "x" * 262_143,
}


def run(binary, root, code):
    p = subprocess.run([binary, "--root", root, "script", "-", "--dry-run"], input=code.encode(), capture_output=True, timeout=60)
    return p.returncode, p.stdout.decode("utf8", "replace"), p.stderr.decode("utf8", "replace")


def main():
    reference, candidate = sys.argv[1:3]
    only = set(sys.argv[3:])
    differs = 0
    with tempfile.TemporaryDirectory() as tmp:
        root = str(pathlib.Path(tmp) / "r")
        subprocess.run([reference, "--root", root, "open"], check=True, capture_output=True)
        for name, code in PROGRAMS.items():
            if only and name not in only:
                continue
            want, got = run(reference, root, code), run(candidate, root, code)
            if want != got:
                differs += 1
                print(f"DIFFERS {name}\n  want {want[0]} {(want[1] + want[2])[:600]}\n  got  {got[0]} {(got[1] + got[2])[:600]}")
    total = len(only or PROGRAMS)
    print(json.dumps({"programs": total, "same": total - differs, "different": differs}))
    return 1 if differs else 0


sys.exit(main())
