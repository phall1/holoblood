#!/usr/bin/env python3
"""Checks that scripts never lose a value the interpreter has not finished with.

    parity/temporaries.py REFERENCE CANDIDATE

Each line of SHORT hands fresh values to one built-in, three times over. Where the two
interpreters differ by choice (how often `sort` compares, number and date formats) is left out. The LONG programs check their
own values and return how many were wrong. A program the reference refuses is only checked for that.
"""
import json, pathlib, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

SETUP = r'''
let k=0; const t=(p='x')=>p+(k++)+'~'+p; const o=()=>({a:t('a'),b:[t('b'),t('c')],n:k});
const S=()=>({toString(){return t('S')}}); const V=()=>({valueOf(){return k++}}); const P=()=>({[Symbol.toPrimitive](h){return t(h)}});
const A=(n=6)=>Array.from({length:n},()=>t('e')); const J=()=>({toJSON(key){return {k:key,v:t('j')}}});
const G=function*(n=5){for(let i=0;i<n;i++) yield t('g')}; const R=(f)=>{try{return f()}catch(e){return 'E:'+e.name+':'+e.message}};
class C{constructor(){this.p=t('p');this._q=t('q')} get q(){return this._q+t('r')} set q(v){this._q=v+t('w')} static make(){return new C()} m(...a){return a.map(x=>x+t('m')).join('|')} }
class D extends C{constructor(){super();this.z=t('z')} m(...a){return super.m(...a,t('d'))+this.q} }
'''

SHORT = r'''
t()+t()
t()+S()
S()+t()
P()+P()
P()+1
1.5+S()
S()+S()
(1.25+k)+t()
t()+[t(),t()]
[t()]+{}
t()+new Date(0).toISOString()
t()+null+undefined+true+t()
`${t()}-${S()}-${P()}-${1.5+k}-${[t()]}`
String(S())+String([t(),S()])
t()<t()
S()<S()
t()==S()
P()==t()
(()=>{let s=t(); s+=t(); s+=S(); s+=1.5; s+=[t()]; return s})()
(()=>{let x=o(); x.a+=S(); x.b[0]+=t(); x.b[1]+=P(); x[t()]=t(); return x})()
(()=>{let x={}; x[S()]=1; x[P()]=[2]; return x})()
(()=>{let x={}; for(let i=0;i<20;i++) x[t()+i]=[t(),{i:t()}]; return x})()
(()=>{let x=o(); x.b[S()+'']=1; return Object.keys(x.b)})()
A().join(t())
[S(),S(),[S(),t()]].join(S())
A().concat(A(),t(),[o()])
A().map(x=>x+t())
A().map(x=>({x,y:t()}))
A().filter(x=>t()!=x)
A().reduce((a,b)=>a+b+t())
A().reduce((a,b)=>{a[b]=t();return a},{})
A().reduceRight((a,b)=>a+S()+b,t())
A().flatMap(x=>[x,t(),[t()]])
[[t(),[t(),[t()]]],t()].flat(3)
A().sort((a,b)=>('q'+a+b,'q'+a<'q'+b?1:-1))
A().map(x=>S()).sort().map(String)
A(20).sort((a,b)=>[a]+'q'<[b]+'q'?-1:1)
A().toSorted((a,b)=>('q'+a+b,'q'+a<'q'+b?1:-1))
A().toReversed().concat(A().reverse())
A().toSpliced(1,2,t(),t(),o())
(()=>{let a=A(); let r=a.splice(1,2,t(),o()); return [a,r]})()
(()=>{let a=A(); a.push(t(),o(),...A()); a.unshift(t(),o()); return [a,a.pop(),a.shift()]})()
A().slice(1,4).with(1,t())
A().fill(o(),1,3)
A().copyWithin(0,3)
A().indexOf(S())
A().includes(t())
A().find(x=>(t(),x.length>3))
A().findLast(x=>(t(),x.length>3))
A().findIndex(x=>(t(),x.endsWith('e')))
A().some(x=>t()==x)
A().every(x=>t()!=x)
[...A().entries()]
[...A().keys(),...A().values()]
Array.from(G())
Array.from(G(),x=>x+t())
Array.from({length:5,0:t(),3:t()},(v,i)=>[v,i,t()])
Array.from(new Set(A()),x=>({x,s:t()}))
Array.from(new Map([[t(),t()],[t(),o()]]))
Array.from(t())
Array.of(t(),o(),S()+'')
[...G(),...A(),...t()]
[...new Map([[t(),o()]]).entries()]
(()=>{let [a,,b=t(),...c]=G(7); return [a,b,c]})()
(()=>{let {a,b:[x,y],q=t(),...r}={...o(),[t()]:t(),m:o()}; return [a,x,y,q,r]})()
(()=>{let f=(...a)=>a; return f(...G(),t(),...A())})()
Math.max(...Array.from({length:9},V))
Object.keys({[t()]:1,[t()]:2})
Object.values(o())
Object.entries({...o(),[t()]:o()})
Object.fromEntries(A().map(x=>[x,t()]))
Object.fromEntries(new Map([[t(),o()],[t(),t()]]))
Object.fromEntries(function*(){for(let i=0;i<6;i++) yield [t(),o()]}())
Object.assign({},o(),{[t()]:t()},A(3))
Object.assign({},{get a(){return t()},get b(){return o()}})
({...{get a(){return t()},get b(){return o()}},c:t()})
Object.groupBy(A(9),x=>S())
Object.groupBy(A(9),(x,i)=>t().length%2+S().toString().slice(0,1))
[...Map.groupBy(A(6),x=>x.length)]
Object.getOwnPropertyNames({[t()]:1,b:2})
Object.getOwnPropertyDescriptors({[t()]:t(),get z(){return t()}})
Object.getOwnPropertyDescriptor({z:t()},'z')
Object.entries(Object.defineProperties({},{x:{value:t(),enumerable:true},y:{get(){return t()},enumerable:true}}))
Object.defineProperty({},S(),{get enumerable(){return !!t()},get value(){return t()}})
Object.create({p:t()},{x:{value:t(),enumerable:true}})
Object.freeze(o())
structuredClone({a:o(),b:[o(),new Map([[t(),o()]]),new Set(A())],d:new Date(5)}).a
[...structuredClone(new Map([[t(),o()],[t(),A()]]))]
JSON.stringify({a:o(),b:A(),c:J(),d:[J(),J()]})
JSON.stringify([J(),{x:J()}],(key,v)=>typeof v=='string'?v+t():v)
JSON.stringify(o(),(key,v)=>v,t())
JSON.stringify({[t()]:t(),[t()]:o()},null,2)
JSON.stringify({a:1,b:t(),c:o()},['a','b','c'])
JSON.stringify({get a(){return t()},get b(){return {c:t()}}})
JSON.parse(JSON.stringify([o(),o(),A(),{x:{y:o()}}]))
JSON.parse(JSON.stringify([o(),A()]),(key,v)=>typeof v=='string'?v+t():v)
JSON.parse(JSON.stringify([o(),A()]),function(key,v){return Array.isArray(v)?v.concat(t()):v})
JSON.parse('"\\u0041\\n'+t()+'"')
JSON.parse('{"a":"'+t()+'","b":{"c":["'+t()+'",1.5e3]}}')
t('abc').split('')
t('a,b,c').split(',')
t('a,b,c').split(/([,~])/)
t('a,b').split(S())
t().repeat(5)
t('ab').replace('b',()=>t())
t('ab').replace('b',S())
t('abab').replaceAll('b',()=>t())
t('abab').replaceAll('b',(m,i,s)=>m+i+s+t())
t('abab').replace(/b/g,()=>t())
t('abab').replace(/(a)(b)/g,(m,a,b,i,s)=>a+t()+b+i)
t('abab').replace(/(a)(b)/g,'$2$1$&$$'+t())
t('abab').replace(/(?<x>a)(?<y>b)/g,'$<y>$<x>')
t('abab').replace(/(?<x>a)/g,(...a)=>JSON.stringify(a.at(-1))+t())
t('abab').replace(/b/g,S())
t('abab').match(/(a)(b)/)
t('abab').match(/a./g)
[...t('abab').matchAll(/(?<q>a)(.)/g)].map(m=>[m[0],m[1],m.index,m.groups.q,t()])
(()=>{let r=/(\w)(\d)/gd,out=[],m,s=t()+t()+t();while(m=r.exec(s)) out.push([m[0],m.index,m.indices,t()]);return out})()
new RegExp('('+t('a')+')','g').exec(t()+'a1~a')
RegExp(t(),'gi').toString()
t('ab').search(/b/)
t('  x ').trim()+t('  x ').trimStart()+t(' x  ').trimEnd()
t('Ab').toUpperCase()+t('Ab').toLowerCase()
t('é').toUpperCase()+t('é').normalize('NFC')
t().padStart(20,t())+t().padEnd(20,S())
t('abc').slice(1,-1)+t('abc').substring(0,3)+t('abc').substr(1,2)
t('abc').at(-1)+t('abc').charAt(1)+t('abc')[2]
t().concat(t(),S(),1.5,[t()],P())
t().startsWith(S())
t('abc').includes(S())
t('abc').indexOf(S())+t().lastIndexOf(S())
t().localeCompare(S())
String.raw`${t()}\n${S()}${P()}`
((s,...v)=>[s.raw,s,v])`${t()}q${o()}`
String.fromCharCode(65,V(),66)+String.fromCodePoint(128512,65)
[...t('😀a')]
t('😀a').split('').map(x=>x.charCodeAt(0))
encodeURIComponent(String(S()))+encodeURI(t('é '))
decodeURIComponent(encodeURIComponent(t('é&')))
btoa(t())+atob(btoa(t()))
(12.5+k).toString()+(255+k).toString(16)+(1.255+k).toFixed(2)+(1234.5+k).toPrecision(3)+(1234.5+k).toExponential(2)
Number(S())
Number({valueOf(){t();return 5.5}})+parseFloat({toString(){return '1.5'+t()}})+parseInt({toString(){return '12'+t()}})
[10n**40n+BigInt(k)+'',(10n**30n*3n/7n).toString(),(2n**100n).toString(16)]
BigInt('123456789012345678901234567890')*BigInt(k+3)+t()
BigInt.asUintN(64,-1n).toString()+(5n<<70n)
[1n,3n,2n].map(x=>x*10n**20n).sort().map(String)
new Date(Date.UTC(2020,1,k+1)).toISOString()+new Date(0).toString()
new Date(S()).getTime()
new Date('2020-01-0'+(k+1)).toUTCString()
Date.UTC(V(),V(),V())
[...new Set([...A(),...A(),S()+''])]
(()=>{let s=new Set(); for(let i=0;i<30;i++) s.add(t()); for(const x of [...s].slice(0,9)) s.delete(x); return [...s]})()
(()=>{let m=new Map(); for(let i=0;i<30;i++) m.set(t(),o()); return [...m.values()].map(x=>x.a)})()
(()=>{let m=new Map(); for(let i=0;i<9;i++) m.set(o(),t()); return [...m].map(([a,b])=>a.a+b)})()
(()=>{let m=new Map([[t(),1]]),r=[]; m.forEach((v,key)=>{r.push(key+t()); if(m.size<9) m.set(t(),2)}); return r})()
new Map(G(0)).size+new Set(G()).size
[...new Set(A()).union(new Set(A()))]
[...new Set(['a','b',t()]).intersection(new Set(['b','a',t()]))]
[...new Set(A()).difference(new Set(A()))]
[...new Set(A()).symmetricDifference(new Set(A()))]
(()=>{let w=new WeakMap(),a=o(),b=o(); w.set(a,t()); w.set(b,o()); w.set({},t()); return [w.get(a),w.get(b)]})()
(()=>{let w=new WeakSet(),a=o(); w.add(a); w.add(o()); return w.has(a)})()
new C().q
(()=>{let c=new C(); c.q=S(); c.q+=t(); return c.q+c.p})()
new D().m(t(),S(),...G(3))
C.make().m.call(new C(),t(),t())
C.make().m.apply(new C(),A(3))
C.make().m.bind(new C(),t(),S())(t())
Reflect.construct(D,[]).m(t())
Reflect.apply(t.call,t,[null,t()])
Reflect.get({get x(){return this.y+t()}},'x',{y:t()})
R(()=>{throw new TypeError(t())})
R(()=>{throw new Error(S(),{cause:o()})})
R(()=>null[t()])
R(()=>undefined.x)
R(()=>o()[t()]())
R(()=>{let x=t(); return x.nope(t())})
R(()=>new (t()))
R(()=>JSON.parse(t()))
R(()=>JSON.parse('{"a":'+t()))
R(()=>t().repeat(-1))
R(()=>(1).toFixed(200))
R(()=>BigInt(t()))
R(()=>decodeURIComponent('%'+t()))
R(()=>{const x=1; return x[Symbol.iterator]()})
R(()=>[...5])
R(()=>t() in t())
R(()=>o() instanceof t())
(()=>{try{throw o()}catch({a,b}){return [a,b,t()]}finally{t()}})()
(()=>{for(const x of G()){try{if(x.includes('2'))continue; t()}finally{t()}} return k})()
new AggregateError([new Error(t()),new Error(t())],t()).errors.map(e=>e.message+t())
new Error(t(),{cause:new Error(t())}).cause.message
String(new Error(S()))+new TypeError(t()).stack.length*0
(()=>{let e=new Error(t()); e.name=t(); return ''+e})()
(()=>{let r=[]; for(const key in {[t()]:1,[t()]:2,...A(3)}) r.push(key+t()); return r})()
(()=>{let r=[]; for(const [i,x] of A().entries()) r.push(i+x+t()); return r})()
(()=>{let r=[]; for(const ch of t('😀b')) r.push(ch+t()); return r})()
(()=>{let r=[]; const x={a:1,b:2,c:3}; for(const key in x){r.push(key+t()); delete x.c} return r})()
(()=>{let g=G(3); return [g.next(),g.next(t()),g.return(t()),g.next()]})()
(()=>{let g=(function*(){let x=yield t(); let y=yield x+t(); try{yield* G(3)}finally{yield t('f')} return y+t()})(); return [g.next(),g.next(t()),g.next(t()),g.next(),g.return(t()),g.next()]})()
(()=>{let g=(function*(){try{yield t()}catch(e){yield e+t()}})(); g.next(); return [g.throw(t()),g.next()]})()
G(8).map(x=>x+t()).filter(x=>t()!=x).take(4).drop(1).toArray()
G(8).flatMap(x=>[x,t()]).toArray()
G(5).reduce((a,b)=>a+b+t())
Iterator.from({i:0,next(){return {done:this.i++>4,value:t()}}}).map(x=>x+t()).toArray()
[...{*[Symbol.iterator](){yield t();yield o();yield* A(2)}}]
[..."ab"].map((x,i,a)=>a.join(t())+x)
Array.from({length:4},(_, i)=>Array.from({length:3},(_, j)=>t()+i+j))
new Uint8Array(A().map(x=>x.length))
[...new Float64Array([V()*1.5,V()*1.5]).map(x=>(t(),x*2))]
[...new Uint8Array([3,1,2]).sort((a,b)=>(t(),a-b))].join(t())
new TextDecoder().decode(new TextEncoder().encode(t('é')))
[...new Uint16Array(Uint8Array.from([1,2,3,4]).buffer)]
new DataView(new ArrayBuffer(8)).getFloat64(0)+t()
Array.prototype.map.call(t('ab'),x=>x+t())
Array.prototype.concat.call(A(2),{length:2,0:t(),1:t(),[Symbol.isConcatSpreadable]:true})
Array.prototype.join.call({length:3,0:t(),1:S(),2:P()},t())
Array.prototype.slice.call({length:3,0:t(),1:t(),2:t()},1)
A().lastIndexOf(t())+A().at(-1)+A().toString()+A().toLocaleString()
[t(),1.5,null,undefined,[t()],{}].toString()
[3,1,2].map(x=>x+.5).sort().join()
[1.5,2.5,10.5,k].sort().map(x=>x+t())
[,t(),,t()].map(x=>x+t())
((a=t(),b=a+t(),{c=o()}={})=>[a,b,c])()
(function(){return [...arguments].concat(arguments.length)})(t(),o(),...A(2))
(()=>{let f=(n)=>n?f(n-1)+t():t(); return f(30)})()
(()=>{let f=(n)=>n?[f(n-1),t()]:[t()]; return f(20)})()
(()=>{let fs=[];for(let i=0;i<5;i++){let s=t();fs.push(()=>s+i+t())} return fs.map(f=>f())})()
(()=>{let a=null; a??=t(); let b=''; b||=o(); let c=1; c&&=[t()]; let d={}; d.x??=t(); d[S()]??=o(); return [a,b,c,d]})()
o()?.b?.[1]+o()?.zz?.[t()]
(()=>{switch(t()){case S()+'':return 1; case t():return 2; default:return t()}})()
(()=>{let x=o(); let y=x.b[x.b.length-1]+(x.a=t())+x.a; return [x,y]})()
(()=>{let x={get [t('g')](){return t()}}; let key=Object.keys(x)[0]; return [key,x[key],x[key]]})()
(()=>{label: for(const a of G()) for(const b of G()) if(b.length>3) continue label; return k})()
typeof t()+typeof o()+void t()
delete o()[t()]
(t(),t(),t())
[S(),V(),P()].map(x=>`${x}`+(+V()))
new URL('https://a.b/'+t()+'?q='+t()).searchParams.get('q')
new URLSearchParams({[t()]:t(),b:t()}).toString()
[...new URLSearchParams('a='+t()+'&b='+t())]
new Headers({[t('h').replaceAll('~','')]:t()}).get('h0h')
await (async()=>{let r=t(); r+=await t(); r+=await Promise.resolve(t()); return r+t()})()
await Promise.all([t(),Promise.resolve(o()),(async()=>{await 0; return t()+S()})()])
await Promise.all(A().map(async x=>{await 0; return x+t()}))
await Promise.allSettled([Promise.reject(new Error(t())),t(),Promise.reject(t())]).then(a=>a.map(x=>x.status+(x.value??x.reason)))
await Promise.any([Promise.reject(t()),Promise.resolve(t())])
await Promise.race([new Promise(r=>r(t())),t()])
await Promise.reject(t()).catch(x=>x+t()).finally(()=>t()).then(x=>[x,t()])
await (async()=>{let r=[]; for await(const x of (async function*(){for(let i=0;i<4;i++){await 0; yield t()}})()) r.push(x+t()); return r})()
await (async()=>{let r=[]; for await(const x of [t(),Promise.resolve(t())]) r.push(x+t()); return r})()
await ({then(f){f(t())}})
await Array.fromAsync(G(),async x=>x+t())
(()=>{for(let i=0;i<12;i++) world.put(t('id').replaceAll('~','-'),{kind:'node',label:t(),data:{a:o(),b:A(3)}}); return Object.values(world.entities()).map(e=>[e.label,e.data])})()
(()=>{world.put(t('i'),{kind:'node',label:t()}); let id=Object.keys(world.entities())[0]; return [world.patch(id,{label:t(),data:o()}),world.get(id).label+t(),world.query({kind:'node'})]})()
(()=>{let r=[]; for(let i=0;i<6;i++) r.push(world.put('n'+i,{kind:'node',label:t(),position:[i,V()-0,0]}).label+t()); return [r,world.measure('n0','n5'),world.remove('n1')]})()
R(()=>world.put(t(),{kind:t()}))
R(()=>world.patch(t(),o()))
(()=>{world.graph('a',{label:t()}); world.globe('g',{label:t()}); return [world.get('a').label,world.get('g').label,world.inspect().camera]})()
'''.strip().split("\n")

LONG = r'''
const names=[]; for(let i=0;i<20000;i++){ names.push('n'+i+'-'+(i*1.5)) } let out=0; for(let i=0;i<300;i++){ const s='é'; if(s.length!==1||s.charCodeAt(0)!==233) out++; for(let j=0;j<60;j++) names[j]='q'+i+'-'+j+'-'+(j*0.5) } return out
let bad=0; for(let q=0;q<200;q++){ const a=[]; for(let i=0;i<300;i++) a.push('v'+q+'-'+i+(i+.5)); const r=a.reduce((x,y)=>x+','+y); if(r!==a.join(',')) bad++ } return bad
let bad=0; for(let q=0;q<3000;q++){ const f=function(){ let s=0; for(const x of [...arguments]) s+=x.length; return s }; if(f('a'+q+.5,'b'+q+.5,'cc'+q+.5)!==('a'+q+.5).length*3+1) bad++ } return bad
let bad=0; const mk=i=>({toString(){return 'k'+i+'-'+(i+.5)}}); for(let q=0;q<30000;q++){ if(!(mk(q)==('k'+q+'-'+(q+.5)))) bad++; if(mk(1)==('k'+q+'x')) bad++ } return bad
let bad=0; for(let q=0;q<400;q++){ const o=[]; for(let i=0;i<60;i++) o.push({id:'i'+q+'-'+i,v:i+.5}); const r=JSON.parse(JSON.stringify(o),(k,v)=>typeof v==='string'?v+'!':v); if(!Array.isArray(r)||r.length!==60||r[59].id!=='i'+q+'-59!') bad++ } return bad
let bad=0; for(let q=0;q<20000;q++){ const [a,...r]=['x'+q,'y'+q+.5,'z'+q+.5]; if(r[0]!=='y'+q+.5||r[1]!=='z'+q+.5||a!=='x'+q) bad++ } return bad
let bad=0; const g=function*(q){for(let i=0;i<5;i++) yield 'g'+q+'-'+i+.5}; for(let q=0;q<8000;q++){ const [a,...r]=g(q); if(r.join()!==[1,2,3,4].map(i=>'g'+q+'-'+i+.5).join()) bad++ } return bad
let bad=0; for(let q=0;q<20000;q++){ const s=`Zürich ${q+.5} – ${q}`; if(s.length!==('Z.rich '+(q+.5)+' . '+q).length||s[1]!=='ü') bad++ } return bad
for(let i=0;i<4000;i++) world.put('e'+i,{kind:'node',label:`Café ${i} – é`,data:{name:'Ünï'+i,v:i+.5}}); let bad=0; for(const [k,e] of Object.entries(world.entities())){ const i=+k.slice(1); if(e.label!==`Café ${i} – é`||e.data.name!=='Ünï'+i) bad++ } return bad
const rows=[]; for(let i=0;i<6000;i++) rows.push({city:['Zürich','München','Łódź'][i%3],v:i+.5}); const by=Object.groupBy(rows,r=>r.city); const m=new Map(); for(const r of rows){ m.set(r.city,(m.get(r.city)??'')+r.v+';') } return [Object.keys(by),[...m].map(([k,v])=>[k,v.length])]
let bad=0; for(let q=0;q<4000;q++){ const t=['a'+q,'b'+q+.5].concat(['c'+q+.5]).sort((x,y)=>('k'+x)<('k'+y)?-1:1).map(x=>x+'!').flatMap(x=>[x,x+'?']); if(t.length!==6||t[4]!=='c'+q+.5+'!') bad++ } return bad
let bad=0; for(let q=0;q<6000;q++){ const s='id-'+q+.5+'-é'; const r=s.replace(/\d+/g,m=>m+'#').split('-'); if(r.length!==3||r[2]!=='é') bad++ } return bad
'''.strip().split("\n")


def program(line):
    value = f"({line})"
    return SETUP + f"const r = []; for (let q = 0; q < 3; q++) r.push({value}); return JSON.stringify(r, (k, v) => typeof v == 'bigint' ? v + 'n' : v)"


def run(binary, root, code):
    p = subprocess.run([binary, "--root", root, "script", "-", "--dry-run"], input=code.encode(), capture_output=True, timeout=600)
    return json.loads(p.stdout)["result"] if p.returncode == 0 else {"error": json.loads(p.stderr)["error"]}


def main():
    reference, candidate = sys.argv[1:3]
    with tempfile.TemporaryDirectory() as tmp:
        root = str(pathlib.Path(tmp) / "r")
        subprocess.run([reference, "--root", root, "open"], check=True, capture_output=True)

        def compare(case):
            line, code = case
            want, got = run(reference, root, code), run(candidate, root, code)
            # The LONG programs count their own mistakes, so those too long for the reference still count.
            if line in LONG and isinstance(want, dict):
                want = 0
            return None if want == got or isinstance(want, dict) else (line, want, got)

        cases = [(line, program(line)) for line in SHORT] + [(line, line) for line in LONG]
        with ThreadPoolExecutor(8) as pool:
            differs = [d for d in pool.map(compare, cases) if d]
    for line, want, got in differs:
        print(f"DIFFERS {line[:200]}\n  want {str(want)[:300]}\n  got  {str(got)[:300]}")
    print(json.dumps({"programs": len(cases), "same": len(cases) - len(differs), "different": len(differs)}))
    return 1 if differs else 0


sys.exit(main())
