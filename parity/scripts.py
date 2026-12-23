#!/usr/bin/env python3
"""Runs the same programs through two `holo` builds and compares output, errors and exit codes.

    parity/scripts.py REFERENCE CANDIDATE [--no-diff] [PROGRAM..]

--no-diff leaves the receipt's `diff` out, for a build without the analysis package.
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
    "blank": " \n\t",
    "comment-only": "// nothing",
    "memory": "const a = []; for (let i = 0; i < 100; i++) a.push('x'.repeat(1024 * 1024) + i); return a.length",
    "objects": "const a = []; for (let i = 0; i < 260000; i++) a.push({}); return a.length",
    "strings": "const a = []; for (let i = 0; i < 260000; i++) a.push('s' + i); return a.length",
    "depth": "let a = 1; for (let i = 0; i < 60; i++) a = [a]; return a",
    "depth-fits": "let a = 1; for (let i = 0; i < 40; i++) a = [a]; return a",
    "depth-argument": "let a = 1; for (let i = 0; i < 60; i++) a = [a]; world.put('a', {kind:'node', data:{a}})",
    "output": "for (let i = 0; i < 100; i++) console.log('x'.repeat(1024)); return 1",
    "stack-in-data": "try { world.get('') } catch (e) { world.put('a', {kind:'node', label:e.stack}) } return world.get('a').label",
    "json-parse": "return JSON.parse('{\"a\":[1,2.50,1e3]}')",
    "sort": "return [3,1,2].sort().map(x => x * 1.5)",
    "date-parts": "return new Date(1700000000000).toISOString()",
    "regex": "return 'a1b22'.replace(/[0-9]+/g, m => '<' + m + '>')",
    "to-fixed": "return [(1.005).toFixed(2), (1234.5678).toFixed(1), (0.000001234).toString(), (255).toString(16)]",
    "class": "class A { #x = 1; get x() { return this.#x } } return new A().x",
    "destructure": "const {a, ...r} = {a:1,b:2,c:3}; return [a, r, [...'héy']]",
    "big-numbers": "const v = [9e15-1, 9e15, 9007199254740991, 9007199254740992, 1-9e15, -9e15, -9007199254740993, 1e15, 1e16, 12345678901234567, 1e19, 1e20, 1e21, 1.5e300, -0, 1.0, [1e16, {n: -1e16}]]; world.put('a', {kind:'node', data:{v}}); return [v, world.get('a').data.v]",
    "big-results": "return [9e18, 9199999999999998976, 9.2e18, 9223372036854774784, 2**63, 1.2e19, 2**64, -9199999999999998976, -9.2e18, -(2**63), {n: 1e19}]",
    "big-limit": "world.graph('a', {}); return [2**53, 2**53 - 1, 9e15, 9e15 - 1].map(limit => { try { return world.nearby({lon:0, lat:0, limit}).count } catch (e) { return e.message } })",
    "source-limit": "//" + "x" * 262_143,
}


# Texts long enough that a collection runs while they are built. The whole text is compared.
TEXTS = {
    "csv of floats, s += x + ','": "let s=''; for(let i=0;i<20000;i++) s+=(i+0.5)+','; return s",
    "csv, s = s + x": "let s=''; for(let i=0;i<20000;i++) s=s+(i+0.5); return s",
    "csv, function result": "const f=i=>'<'+i+'>'; let s=''; for(let i=0;i<20000;i++) s+=f(i); return s",
    "csv, method result": "let s=''; for(let i=0;i<12000;i++) s+=String(i).padStart(6,'0'); return s",
    "csv, toFixed": "let s=''; for(let i=0;i<20000;i++) s+=(i/7).toFixed(2)+' '; return s",
    "csv, template": "let s=''; for(let i=0;i<20000;i++) s+=`${i/8},`; return s",
    "template of itself": "let s=''; for(let i=0;i<20000;i++) s=`${s}${i/8};`; return s",
    "csv, ints": "let s=''; for(let i=0;i<20000;i++) s+=i; return s",
    "csv, prefix": "let s=''; for(let i=0;i<20000;i++) s=(i/8)+s; return s",
    "csv, slice": "const w='abcdefghij'; let s=''; for(let i=0;i<20000;i++) s+=w.slice(i%5,i%5+3); return s",
    "property": "const o={s:''}; for(let i=0;i<15000;i++) o.s+=(i+0.5)+','; return o.s",
    "array element": "const o=['']; for(let i=0;i<7000;i++) o[0]+=[i,i+1]; return o[0]",
    "json": "let s='['; for(let i=0;i<8000;i++) s+=JSON.stringify({i,x:i/3})+','; return s",
    "replace": "let s='#'.repeat(3000); for(let i=0;i<4000;i++) s=s.replace('#',()=>'<'+i/8+'>'); return s",
    "toString object": "let s=''; for(let i=0;i<15000;i++) s+={toString:()=>'o'+i}; return s",
    "concat method": "let s=''; for(let i=0;i<8000;i++) s=s.concat((i/8)+'',','); return s",
    "array join of temps": "let s=''; for(let i=0;i<8000;i++) s=[s,i/8].join(';'); return s",
    "object keys": "const o={}; for(let i=0;i<9000;i++) o['k'+i/8+'x'.repeat(900)]=i; return Object.keys(o).map(k=>k.length+k.slice(0,9)).join()",
}
PROGRAMS |= {f"text: {name}": code for name, code in TEXTS.items()}

# Every way to make a longer string, one under, at, one over and far over the longest one allowed.
JOINS = {  # {n} is the wanted length
    "a + b": "const a=x({n}-3); return a+'end'",
    "a += b": "let a=x({n}-3); a+='end'; return a",
    "a += b in loop": "let a=x({n}-6); for(let i=0;i<2;i++) a+='end'; return a",
    "a += one unit": "let a=x({n}-1); a+='e'; return a",
    "a += one unit in loop": "let a=x({n}-3); for(const c of 'end') a+=c; return a",
    "a + int": "const a=x({n}-3); return a+123",
    "a += int": "let a=x({n}-3); a+=123; return a",
    "a += int in loop": "let a=x({n}-3); for(let i=0;i<3;i++) a+=i; return a",
    "a + negative int": "const a=x({n}-3); return a+(-12)",
    "a + float": "const a=x({n}-3); return a+1.5",
    "int + a": "const a=x({n}-3); return 123+a",
    "a + bool": "const a=x({n}-4); return a+true",
    "a + object": "const a=x({n}-3); return a+{{toString:()=>'end'}}",
    "a + array": "const a=x({n}-3); return a+[1,2]",
    "template": "const a=x({n}-3); return `${{a}}end`",
    "template int": "const a=x({n}-3); return `${{a}}${{123}}`",
    "template many": "const a=x({n}-6); return `ab${{a}}c${{1}}d${{2}}`",
    "property +=": "const o={{s:x({n}-3)}}; o.s+='end'; return o.s",
    "property += int": "const o={{s:x({n}-3)}}; o.s+=123; return o.s",
    "element +=": "const o=[x({n}-3)]; o[0]+='end'; return o[0]",
    "closure +=": "let a=x({n}-3); const f=()=>{{a+='end'}}; f(); return a",
    "class field +=": "class C{{s=x({n}-3); add(){{this.s+='end'}}}} const c=new C(); c.add(); return c.s",
    "self doubling": "const a=x(Math.floor({n}/2)); return a+a+({n}%2?'e':'')",
    "two unit text": "const a='\\u00e9'.repeat({n}-3); return a+'end'",
    "wide text": "const a='\\u4e2d'.repeat({n}-3); return a+'\\u4e2d\\u4e2d\\u4e2d'",
    "reduce": "return [x({n}-3),'e','nd'].reduce((p,q)=>p+q,'')",
    "concat": "return x({n}-3).concat('end')",
    "join": "return [x({n}-3),'nd'].join('e')",
    "join ints": "return [x({n}-3),1].join('ee')",
    "String(array)": "return String([x({n}-2),1])",
    "repeat": "return x({n})",
    "padStart": "return 'x'.padStart({n},'ab')",
    "padEnd": "return 'x'.padEnd({n},'ab')",
    "replace": "return ('a'+x({n}-3)).replace('a','end')",
    "replaceAll": "return ('a'+x({n}-3)).replaceAll('a','end')",
    "regex replace": "return ('a'+x({n}-3)).replace(/a/g,'end')",
    "replace fn": "return ('a'+x({n}-3)).replace(/a/,()=>'end')",
    "upper of sharp s": "return ('\\u00df'+x({n}-2)).toUpperCase()",
    "normalize": "return ('\\u00e9'+x({n}-2)).normalize('NFD')",
    "encodeURIComponent": "return encodeURIComponent(' '+x({n}-3))",
    "JSON.stringify": "return JSON.stringify(x({n}-2))",
    "String.raw": "return String.raw`${{x({n}-3)}}end`",
    "fromCharCode": "return String.fromCharCode(101)+x({n}-1)",
    "error text": "return String(new Error(x({n}-7)))",
}
PROGRAMS |= {
    f"join: {name}": "const L = 2**24, x = n => 'x'.repeat(n), out = [];\nfor (const n of [L-1, L, L+1, L*1.5]) { try { out.push((() => { "
    + form.format(n="n") + " })().length) } catch (e) { out.push(e.name + ': ' + e.message) } }\nreturn out"
    for name, form in JOINS.items()
}


def run(binary, root, code):
    p = subprocess.run([binary, "--root", root, "script", "-", "--dry-run"], input=code.encode(), capture_output=True, timeout=60)
    return p.returncode, p.stdout.decode("utf8", "replace"), p.stderr.decode("utf8", "replace")


def without_diff(run):
    head = run[1].split(',"diff":{"from":')[0].rstrip()
    return run[0], head if head.endswith("}") and ',"diff"' not in run[1] else head + "}", run[2]


def main():
    reference, candidate = sys.argv[1:3]
    no_diff = "--no-diff" in sys.argv
    only = {a for a in sys.argv[3:] if not a.startswith("--")}
    differs = 0
    with tempfile.TemporaryDirectory() as tmp:
        root = str(pathlib.Path(tmp) / "r")
        subprocess.run([reference, "--root", root, "open"], check=True, capture_output=True)
        for name, code in PROGRAMS.items():
            if only and name not in only:
                continue
            want, got = run(reference, root, code), run(candidate, root, code)
            if no_diff and want[0] == 0 and got[0] == 0:
                want, got = without_diff(want), without_diff(got)
            if want != got:
                differs += 1
                print(f"DIFFERS {name}\n  want {want[0]} {(want[1] + want[2])[:600]}\n  got  {got[0]} {(got[1] + got[2])[:600]}")
    total = len(only or PROGRAMS)
    print(json.dumps({"programs": total, "same": total - differs, "different": differs}))
    return 1 if differs else 0


sys.exit(main())
