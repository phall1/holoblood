#!/usr/bin/env python3
"""Calls every built-in of a program with every pair of 32 awkward arguments and compares two `holo` builds.

    parity/arguments.py REFERENCE CANDIDATE [--only TEXT] [--jobs N]

About 470,000 calls. Each call's answer is its value and what it left of its receiver, or the kind of error.
Where the builds differ and Node.js answers as the candidate does, that is counted apart. Exit 1 if other
differences remain outside KNOWN.
"""
import json, os, shutil, subprocess, sys, tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor

# Differences on purpose: the method, and the reason.
KNOWN = {
    "'abcb'.localeCompare": "letters come before case here, as in Node; the reference compares code units",
    "Math.cbrt": "the last digit comes from another library",
    "new Date": "the time of the call",
    "new RegExp": "an array as the flags is no flags, not a syntax error",
    "new Uint8Array": "a function is an array-like of its `length`, as the standard says",
    "new Float64Array": "a function is an array-like of its `length`, as the standard says",
    "new BigInt64Array": "a function is an array-like of its `length`, as the standard says",
    "Buffer.alloc": "the order in which two wrong arguments are refused",
}
PRELUDE = r'''const V=[undefined,null,true,false,'1','',NaN,0,1,2,-1,1.5,-1.5,Infinity,-Infinity,2**32,1n,{},[],[1],['a','b'],{valueOf(){return 2}},()=>1,(a,b)=>a>b?1:-1,/b/g,'b',Symbol.iterator,new Date(0),{length:2,0:5,1:6},new Set([1,2]),new Map([[1,2]]),new Uint8Array([2,1])];
const N=['undefined','null','true','false',"'1'","''",'NaN','0','1','2','-1','1.5','-1.5','inf','-inf','2^32','1n','{}','[]','[1]',"[a,b]",'{valueOf2}','()=>1','cmp','/b/g',"'b'",'sym','date','like','set','map','u8'];
const D=(v,d=0)=>{if(v===undefined)return 'undefined';if(v===null)return 'null';const t=typeof v;if(t==='number')return Object.is(v,-0)?'-0':String(v);if(t==='bigint')return v+'n';if(t==='string')return JSON.stringify(v.length>80?v.slice(0,40)+v.length:v);if(t==='symbol'||t==='function'||t==='boolean')return t=='boolean'?String(v):t;if(d>3)return '..';
if(Array.isArray(v)){const o=[];for(let i=0;i<Math.min(v.length,12);i++)o.push(i in v?D(v[i],d+1):'hole');return '['+o+']'+v.length}if(ArrayBuffer.isView(v)&&!(v instanceof DataView))return v.constructor.name+D([...v],d+1);if(v instanceof ArrayBuffer)return 'AB'+v.byteLength;if(v instanceof Map)return 'M'+D([...v],d+1);if(v instanceof Set)return 'S'+D([...v],d+1);if(v instanceof Date)return 'date'+v.getTime();if(v instanceof RegExp)return String(v)+v.lastIndex;if(v instanceof Error)return v.name;if(v instanceof Promise)return 'promise';if(typeof v.next==='function'){const o=[];for(let i=0;i<8;i++){const n=v.next();if(n.done)break;o.push(D(n.value,d+1))}return 'it['+o+']'}
return '{'+Object.keys(v).slice(0,9).map(k=>k+':'+D(v[k],d+1))+'}'};
const go=(name,mk,m,lists)=>{const R=[];for(const ix of lists){const x=mk();let r;try{r=D(m===''?x(...ix.map(i=>V[i])):m[0]==='^'?new x(...ix.map(i=>V[i])):x[m](...ix.map(i=>V[i])))}catch(e){r='!'+e.name}if(m!==''&&m!=='^'&&typeof x==='object')try{r+=' '+D(x)}catch(e){r+=' !!'}R.push(name+'('+ix.map(i=>N[i])+') '+r)}return R};
'''
METHODS = {
 "[3,1,2]":"at concat copyWithin entries every fill filter find findIndex findLast findLastIndex flat flatMap forEach includes indexOf join keys lastIndexOf map pop push reduce reduceRight reverse shift slice some sort splice toReversed toSorted toSpliced toString unshift values with",
 "[1,,'b',[4,[5,[6]]]]":"at concat copyWithin fill flat includes indexOf join lastIndexOf slice splice toSpliced with",
 "'abcb'":"at charAt charCodeAt codePointAt concat endsWith includes indexOf lastIndexOf localeCompare match matchAll normalize padEnd padStart repeat replace replaceAll search slice split startsWith substring substr toLowerCase trim isWellFormed",
 "(255.5)":"toString toFixed toPrecision toExponential valueOf","(255n)":"toString valueOf",
 "new Map([[1,2],['b',3]])":"get set has delete forEach entries","new Set([1,'b'])":"add has delete forEach union intersection difference symmetricDifference isSubsetOf isSupersetOf isDisjointFrom",
 "new Uint8Array([3,1,2])":"at copyWithin entries every fill filter find findIndex findLast includes indexOf join lastIndexOf map reduce reverse set slice some sort subarray toReversed toSorted with",
 "new Float64Array([3,-0,NaN])":"at fill includes indexOf join slice sort subarray with toSorted","new BigInt64Array([3n,1n])":"at fill includes indexOf with sort slice",
 "new ArrayBuffer(8)":"slice","new DataView(new ArrayBuffer(8))":"getInt8 getUint16 getFloat32 getBigInt64 setInt8 setUint16 setFloat64 setBigInt64",
 "new Date(86400000*400)":"setFullYear setMonth setDate setHours setMinutes setSeconds setMilliseconds setTime setUTCMonth toISOString toJSON getTime",
 "/b(c)?/g":"exec test toString","Math":"max min pow atan2 hypot round trunc sign imul clz32 fround abs floor ceil sqrt cbrt",
 "Object":"keys values entries assign create defineProperty freeze fromEntries getOwnPropertyNames getOwnPropertyDescriptor getPrototypeOf is hasOwn groupBy isFrozen setPrototypeOf",
 "Array":"from of isArray","Number":"isInteger isSafeInteger isFinite isNaN parseFloat parseInt","String":"fromCharCode fromCodePoint raw","JSON":"stringify parse","Date":"UTC parse","BigInt":"asIntN asUintN","Uint8Array":"from of","Map":"groupBy","Symbol":"for keyFor",
 "Buffer":"from alloc concat byteLength isBuffer isEncoding","Buffer.from('abcb')":"indexOf lastIndexOf includes slice subarray toString write fill equals compare copy readUInt8 readInt16LE writeUInt8 writeInt16BE",
 "({a:1,b:2})":"hasOwnProperty propertyIsEnumerable toString isPrototypeOf",
 "[1,2,3][Symbol.iterator]()":"take drop map filter find some every flatMap reduce toArray forEach","new URLSearchParams('a=1&b=2&1=3')":"get getAll has set append delete toString",
}
CALLED = "Number String Boolean BigInt parseInt parseFloat isNaN isFinite encodeURIComponent decodeURI structuredClone atob btoa Symbol Object Array".split()
BUILT = "Array Map Set WeakMap Date RegExp Number String Boolean Object Error AggregateError Uint8Array Float64Array BigInt64Array ArrayBuffer DataView URLSearchParams URL".split()
ARGUMENTS = range(32)
FEW = [0, 1, 4, 6, 8, 10, 11, 17]
LISTS = ([[]] + [[i] for i in ARGUMENTS] + [[i, j] for i in ARGUMENTS for j in ARGUMENTS]
         + [[i, j, k] for i in FEW for j in FEW for k in FEW])
# Few enough calls that a program stays inside the reference's step limit.
AT_ONCE = 170


def jobs():
    for base, names in METHODS.items():
        yield from ((f"{base}.{name}", f"()=>{base}", name) for name in names.split())
    yield from ((name, f"()=>{name}", "") for name in CALLED)
    yield from ((f"new {name}", f"()=>{name}", "^") for name in BUILT)


def ask(binary, root, code):
    env = {**os.environ, "TZ": "UTC"}
    if binary == "node":
        done = subprocess.run(["node", "-e", "console.log(JSON.stringify((()=>{" + code + "\n})()))"], capture_output=True, env=env)
        return json.loads(done.stdout) if done.stdout else []
    done = subprocess.run([binary, "--root", root, "script", "-", "--dry-run"], input=code.encode(), capture_output=True, env=env, timeout=60)
    return json.loads(done.stdout)["result"] if done.returncode == 0 else ["the program stopped: " + done.stderr.decode()[:200]]


def compare(job, reference, candidate, root):
    name, receiver, method = job
    different, by_node = [], 0
    for start in range(0, len(LISTS), AT_ONCE):
        code = PRELUDE + f"return go({json.dumps(name)},{receiver},{json.dumps(method)},{json.dumps(LISTS[start:start + AT_ONCE])})"
        want, got = ask(reference, root, code), ask(candidate, root, code)
        if want == got: continue
        node = ask("node", root, code) if shutil.which("node") else []
        if len(want) != len(got):
            different.append((want[0], got[0], None))
            continue
        for i, (a, b) in enumerate(zip(want, got)):
            n = node[i] if i < len(node) else None
            if a != b and n == b: by_node += 1
            elif a != b: different.append((a, b, n))
    return name, different, by_node


def main():
    args = sys.argv[3:]
    option = lambda name, default: args[args.index(name) + 1] if name in args else default
    reference, candidate = (os.path.abspath(p) for p in sys.argv[1:3])
    chosen = [j for j in jobs() if option("--only", "") in j[0]]
    tally = Counter(calls=len(chosen) * len(LISTS))
    with tempfile.TemporaryDirectory() as root, ThreadPoolExecutor(int(option("--jobs", "6"))) as pool:
        subprocess.run([reference, "--root", root, "open"], check=True, capture_output=True)
        for name, different, by_node in pool.map(lambda j: compare(j, reference, candidate, root), chosen):
            tally["Node.js answers as this build does"] += by_node
            tally["known" if name in KNOWN else "different"] += len(different)
            if name in KNOWN: continue
            for want, got, node in different[:5]: print(f"{name}\n  want {want[:200]}\n  got  {got[:200]}\n  node {str(node)[:200]}")
    print(json.dumps(tally))
    return 1 if tally["different"] else 0


sys.exit(main())
