#!/usr/bin/env python3
"""Generates script programs over every built-in and compares the values two builds return.

    parity/fuzz_scripts.py REFERENCE CANDIDATE [--count N] [--seed N] [--jobs N] [--regex] [--all]

The default is a quick seeded subset. A program is a value of some size and shape, one to four calls,
and sometimes an edit in between; its result and the receiver are described with their types, holes,
signed zeros and lone surrogates. Many share a process. A difference is one of:

  values   both answer, differently. Always a failure.
  refused  one side throws or stops where the other answers. A failure unless a rule in KNOWN covers it.
  known    covered by a rule in KNOWN, each with its reason.
  wording  both throw, with another message. Counted only.

Where Node.js is installed it is asked about each difference: one where Node answers as the candidate
does is a mistake of the reference, so it is known too. --regex makes only regular expressions, and
--all prints known differences as well.
"""
import json, math, os, pathlib, random, re, shutil, subprocess, sys, tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor

PRELUDE = r"""
const H=s=>{let h=s.length,k=s.length>3000?Math.ceil(s.length/3000):1;for(let i=0;i<s.length;i+=k)h=(h*31+s.charCodeAt(i))%1000003;return h};
const T=s=>{let plain=true;for(let i=0;i<s.length;i++){const c=s.charCodeAt(i);if(c<32||c>126){plain=false;break}}if(plain)return s;const o=[];for(let i=0;i<s.length;i++)o.push(s.charCodeAt(i));return 'u:'+o.join()};
const D=(v,d)=>{d=d||0;if(v===undefined)return 'undefined';if(v===null)return null;const t=typeof v;
 if(t==='number')return v!==v?'NaN':v===0&&1/v<0?'-0':v===Infinity?'inf':v===-Infinity?'-inf':v;
 if(t==='string')return v.length<=60?'s:'+T(v):['str',v.length,T(v.slice(0,6)),T(v.slice(-6)),H(v)];
 if(t==='boolean')return v;if(t==='bigint')return 'big:'+v;if(t==='symbol')return 'symbol';if(t==='function')return 'function';
 if(d>4)return 'deep';
 if(Array.isArray(v)){const o=['arr',v.length],n=v.length,put=i=>o.push(i in v?D(v[i],d+1):'hole');
  if(n<=36)for(let i=0;i<n;i++)put(i);else{const k=n>1300?Math.floor(n/(d?30:300)):n>130?7:3;for(let i=0;i<n;i+=k)put(i);for(let i=n-3;i<n;i++)put(i)}
  if(n<40)for(const k of Object.keys(v))if(!(k>=0))o.push(k);return o}
 if(ArrayBuffer.isView(v)){if(v instanceof DataView)return ['view',v.byteLength,v.byteOffset];return ['typed',v.constructor.name,v.byteOffset,D(Array.from(v),d+1)]}
 if(v instanceof ArrayBuffer)return ['buffer',D(Array.from(new Uint8Array(v)),d+1)];
 if(v instanceof Map)return ['map',v.size,D([...v.entries()],d+1)];if(v instanceof Set)return ['set',v.size,D([...v],d+1)];
 if(v instanceof Date)return ['date',D(v.getTime())];if(v instanceof RegExp)return ['re',T(v.source),v.flags,v.lastIndex];
 if(v instanceof Error)return ['err',v.name,T(String(v.message))];if(v instanceof Promise)return 'promise';
 if(typeof v.next==='function'&&typeof v[Symbol.iterator]==='function'){const o=[];for(const x of v){o.push(x);if(o.length>99)break}return ['iter',D(o,d+1)]}
 const k=Object.keys(v),o=['obj',k.length];for(let i=0;i<k.length&&i<40;i++)o.push(T(k[i]),D(v[k[i]],d+1));return o};
const E=[0.5,-1.25,3,1e21,NaN,-0,7];const W=['a','é','ß','😀','B',' ','9','z','','ab'];
const el={int:i=>i%97,neg:i=>50-i%101,frac:i=>i*0.37-3,str:i=>W[i%10]+i%13,mix:i=>[i,'x'+i,null,undefined,true,0.5,-0,NaN,[i],{v:i}][i%10],same:i=>1,nest:i=>i%3?[i,[i+1]]:i,num:i=>i%5?i:E[i%7],wide:i=>['\\ud83d','a\\udc00','😀','\\ud83d\\ude00b'][i%4]+(i>>2),obj:i=>({k:i%4,v:'v'+i})};
const A=(n,k)=>{const a=[];for(let i=0;i<n;i++)a.push(el[k](i));return a};
const holey=(n,k)=>{const a=A(n,k);for(let i=1;i<n;i+=3)delete a[i];return a};
const gap=(n,k)=>{const a=[];if(n>0){a[n-1]=el[k](n-1);a[0]=el[k](0);if(n>9)a[n>>1]=el[k](3)}return a};
const down=(n,k)=>{const a=[];for(let i=n-1;i>=0;i--)a[i]=el[k](i);return a};
const grown=(n,k)=>{const a=[el[k](1),el[k](2)];a.length=n;return a};
const filled=(n,k)=>new Array(n).fill(el[k](5));const blank=(n,k)=>new Array(n);
const from=(n,k)=>Array.from({length:n},(_,i)=>el[k](i));
const S=(n,k)=>{const p={ascii:'abcXYZ 019,-',accent:'aéßñÇ œ',emoji:'a😀b👩‍👧é ',digits:'0123456789',space:' \t\nab ',one:'x',lone:'a\ud83d\ude00\udc00b'}[k];return n?p.repeat(Math.ceil(n/p.length)).slice(0,n):''};
const O=(n,k)=>{const o={};for(let i=0;i<n;i++)o[i%4===3?i:'k'+i]=el[k](i);return o};
const M=(n,k)=>new Map(A(n,k).map((v,i)=>[i%5?'k'+i:i,v]));const U=(n,k)=>new Set(A(n,k));
const Y=(C,n)=>{const t=new C(n);for(let i=0;i<n;i++)t[i]=i*1.5-3;return t};
const YB=(C,n)=>{const t=new C(n);for(let i=0;i<n;i++)t[i]=BigInt(i*3-5);return t};
const G=function*(n){for(let i=0;i<n;i++)yield i%5===4?'g'+i:i;return 'end'};
const out=[];const P=v=>typeof v==='number'&&v!==0?+v.toPrecision(10):v;const R=e=>{out.push(['!',e&&e.name,T(String(e&&e.message)).slice(0,160)])};
"""

INDEX = ["0", "1", "2", "5", "-1", "-2", "-5", "1.5", "-0.5", "0.999", "31", "32", "33", "255", "256", "1024", "4096", "65535", "65536", "1e9", "-1e9", "2**31", "2**32", "2**53", "NaN",
         "Infinity", "-Infinity", "undefined", "null", "'2'", "'x'", "-0", "true"]
COUNT = ["0", "1", "2", "3", "7", "31", "33", "1.9", "-1", "NaN", "undefined", "'3'"]
VALUE = ["0", "-0", "NaN", "1", "3", "0.5", "-7", "'a'", "'é1'", "''", "null", "undefined", "true", "'1'", "[]", "[1,2]", "{}", "{v:1}", "'😀3'", "5n", "1e21", "'x5'", "50", "Infinity", "1e-7"]
TEXT = ["''", "'a'", "'b'", "' '", "','", "'é'", "'ß'", "'😀'", "'👩‍👧'", "'ab'", "'xx'", "'X'", "'$&-'", "'$1'", "'$$'", "'\\ud83d'", "'\\udc00'", "'a\\ude00b'", "'e\\u0301'", "'ΑΣ'", "'0'", "'abcXYZ'", "undefined", "null", "7", "'\\n'"]
MAPPER = ["x=>x", "(x,i)=>i", "(x,i)=>[i,x]", "x=>typeof x", "x=>x+1", "x=>String(x)", "x=>({x})", "(x,i,a)=>a.length", "x=>undefined", "x=>x*2", "(x,i)=>i%2?x:null", "(x,i,a)=>{if(i===1)a.push(9);return x}",
          "(x,i,a)=>{if(i===2)a.length=1;return x}", "(x,i,a)=>{if(i===0)a[3]='new';return x}", "(x,i,a)=>{delete a[i+1];return x}", "x=>`${x}é`", "x=>-x", "x=>[[x]]", "()=>{throw new Error('stop')}"]
TEST = ["x=>x>3", "x=>!!x", "(x,i)=>i%2===0", "(x,i)=>i>40", "x=>typeof x==='string'", "x=>x===undefined", "x=>false", "x=>true", "(x,i)=>i===300", "x=>x!==x", "(x,i,a)=>i===a.length-1", "(x,i,a)=>{if(i===1)a.pop();return true}", "(x,i)=>{if(i===3)throw new TypeError('t');return false}"]
ORDER = ["", "(a,b)=>(+a||0)-(+b||0)", "(a,b)=>(+b||0)-(+a||0)", "(a,b)=>String(b)<String(a)?-1:String(b)>String(a)?1:0", "(a,b)=>0", "(a,b)=>String(a).length-String(b).length", "undefined"]
FOLD = ["(s,x)=>s+x", "(s,x)=>s+String(x)", "(s,x,i)=>i", "(s,x)=>[x]", "(s,x)=>(s>x?s:x)", "(s,x,i,a)=>a.length", "(s,x)=>s"]
START = ["", ",0", ",''", ",[]", ",undefined", ",null"]
PATTERN = ["/a/", "/a/g", "/./g", "/./gu", "/[a-z]+/g", "/[A-Z]/gi", "/\\s+/g", "/\\d+/g", "/(?<n>[a-c])(\\w)?/g", "/(a)|(b)/g", "/^./", "/.$/", "/$/g", "/^/gm", "/(?:)/g", "/é|ß/g", "/\\p{L}/gu", "/\\p{Emoji}/gu", "/(.)\\1/", "/b(?=c)/g", "/(?<=a)b/g",
           "/[^a]/y", "/a*?b/g", "/x{2,3}/g", "/😀/u", "/[😀é]/gu", "/\\bx/g", "/(?!a)./g", "/.*/s", "/(\\d)(\\d)/g", "/./gs", "/A/i", "/ß/gi", "/\\W/g", "/\\u{1F600}/gu", "/z/g", "/[\\ud800-\\udbff]/g", "/\\ud83d/g", "/[😀]/g", "/😀+/g", "/.{2}/g", "/\\S/", "/[\\u0080-\\uffff]+/g", "/[^a]/dg", "/\\ude00./", "/\\ud83d/gu", "/[\\p{L}--[a-f]]/gv", "/(?<!a)[^x]/g", "/\\cJ|\\x61/g"]
KINDS = ["Uint8Array", "Int8Array", "Uint8ClampedArray", "Uint16Array", "Int16Array", "Uint32Array", "Int32Array", "Float32Array", "Float64Array", "Float16Array"]
NUMBER = ["0", "-0", "1", "-1", "0.5", "-0.5", "1.5", "2.5", "-2.5", "0.1", "1/3", "100", "255", "256", "1e21", "1e-7", "123456.789", "-123.456", "1e300", "5e-324", "2**31", "2**32", "2**53", "2**53+2", "-(2**31)", "NaN", "Infinity", "-Infinity", "1.005", "0.000001", "999999999999999900000", "4.35", "1e15", "12345678901234567", "'12'", "'0x1f'", "' 7 '", "'1e3'", "'abc'", "null", "undefined", "true", "[]", "[5]", "{}"]
BASES = ["A"] * 6 + ["holey", "holey", "gap", "gap", "down", "grown", "filled", "blank", "from"]
ELEMENTS = ["int", "int", "neg", "frac", "str", "str", "mix", "mix", "same", "nest", "num", "obj", "wide"]
SCRIPTS = ["ascii", "ascii", "accent", "emoji", "digits", "space", "one", "lone"]

READS = ["readInt8", "readUInt8"] + [f"read{k}{e}" for k in ("Int16", "UInt16", "Int32", "UInt32", "Float", "Double", "BigInt64", "BigUInt64") for e in ("LE", "BE")]
BIG_WRITES = [f"writeBig{k}64{e}" for k in ("Int", "UInt") for e in ("LE", "BE")]
WRITES = [name.replace("read", "write") for name in READS if "Big" not in name]
VIEWS = ["Int8", "Uint8", "Int16", "Uint16", "Int32", "Uint32", "Float16", "Float32", "Float64"]
SETTERS = [f"set{u}{k}" for u in ("", "UTC") for k in ("Milliseconds", "Seconds", "Minutes", "Hours", "Date", "Month", "FullYear")]

# receiver kind -> calls on `x`, each with the kind it returns (None ends the chain).
CALLS = {
    "arr": """x.at({i}) | ; x.concat({a}) arr ; x.concat({v},{a},{v}) arr ; x.concat() arr ; x.copyWithin({i},{i}) arr ; x.copyWithin({i},{i},{i}) arr ; x.entries() it ; x.every({p}) | ; x.fill({v}) arr ; x.fill({v},{i}) arr ;
        x.fill({v},{i},{i}) arr ; x.filter({p}) arr ; x.find({p}) | ; x.findIndex({p}) num ; x.findLast({p}) | ; x.findLastIndex({p}) num ; x.flat() arr ; x.flat({c}) arr ; x.flatMap({f}) arr ; x.includes({v}) | ; x.includes({v},{i}) | ;
        x.indexOf({v}) num ; x.indexOf({v},{i}) num ; x.indexOf(x[x.length>>1]) num ; x.join() str ; x.join({s}) str ; x.keys() it ; x.lastIndexOf({v}) num ; x.lastIndexOf({v},{i}) num ; x.map({f}) arr ; x.map({f}) arr ; x.pop() | ; x.push({v}) num ;
        x.push({v},{v},{v}) num ; x.reduce({r}{z}) | ; x.reduceRight({r}{z}) | ; x.reverse() arr ; x.shift() | ; x.slice() arr ; x.slice({i}) arr ; x.slice({i},{i}) arr ; x.some({p}) | ; x.sort({o}) arr ; x.splice({i}) arr ; x.splice({i},{c}) arr ;
        x.splice({i},{c},{v},{v}) arr ; x.toReversed() arr ; x.toSorted({o}) arr ; x.toSpliced({i},{c}) arr ; x.toSpliced({i},{c},{v},{v}) arr ; x.toString() str ; x.toLocaleString() str ; x.unshift({v}) num ; x.unshift({v},{v}) num ; x.values() it ; x.with({i},{v}) arr ;
        [...x] arr ; [{v},...x,...x] arr ; Array.from(x) arr ; Array.from(x,{f}) arr ; Array.of(...x) arr ; Array.isArray(x) | ; Object.keys(x) arr ; Object.values(x) arr ; Object.entries(x) arr ; Object.assign([],x) arr ; Object.assign({{}},x) obj ; Object.assign(x,{a}) arr ;
        ({{...x}}) obj ; structuredClone(x) arr ; structuredClone({{q:x}}).q arr ; JSON.stringify(x) str ; JSON.parse(JSON.stringify(x)) arr ; JSON.stringify(x,null,2) str ; new Set(x) set ; new Map(x.entries()) map ; Object.fromEntries(x.entries()) obj ; Object.groupBy(x,{f}) obj ;
        Map.groupBy(x,{f}) map ; new Uint8Array(x) typ ; new Float64Array(x) typ ; Int16Array.from(x) typ ; Int32Array.from(x,{f}) typ ; Buffer.from(x) typ ; String(x) str ; `${{x}}` str ; x+'' str ; Object.getOwnPropertyNames(x) arr ; Object.getOwnPropertyDescriptor(x,1) obj ; x.hasOwnProperty({i}) | ; Object.hasOwn(x,{i}) | ; {i} in x | ;
        x[{i}] | ; x.length num ; (x.length={c},x) arr ; (x[{i}]={v},x) arr ; (delete x[{i}],x) arr ; (x.push(...x.slice(0,50)),x) arr ; (()=>{{const o=[];for(const k in x)o.push(k);return o}})() arr ; (()=>{{const o=[];for(const v of x)o.push(v);return o}})() arr ; (()=>{{const [p,q={v},...z]=x;return [p,q,z]}})() arr ;
        (()=>{{const o=[];for(let i=0;i<x.length;i++)o[i]=x[i];return o}})() arr ; (()=>{{const o=[];x.forEach((v,i)=>o.push(i,v));return o}})() arr ; Math.max(...x) num ; Math.min.apply(null,x) num ; P(Math.hypot(...x)) num ; Math.sumPrecise(x) num ; String.fromCharCode(...x) str ; String.fromCodePoint(...x.slice(0,9)) str ; ((...r)=>r)(...x) arr ;
        (function(){{return [arguments.length,arguments[1],Array.from(arguments),Array.prototype.slice.call(arguments,1)]}})(...x) arr ; Array.prototype.map.call({{length:3,0:1,2:5}},{f}) arr ; Array.prototype.concat.call([],x,x) arr ; Object.freeze(x) arr ; Object.isFrozen(x) | ; Object.seal(x) arr ; x.flat(Infinity) arr ; Iterator.from(x) it ; Array.prototype.reverse.call(x.slice(0,3)) arr ;
        await Promise.all(x) arr ; await Promise.allSettled(x.slice(0,40)) arr ; await Array.fromAsync(x) arr ; x.toSorted().at({i}) | ; x.valueOf() arr ; Object.defineProperty(x,{c},{{get(){{return 'got'}},configurable:true,enumerable:true}}) arr ; Object.isExtensible(Object.preventExtensions(x)) | ; x.propertyIsEnumerable({c}) | ; Object.getOwnPropertyDescriptors(x.slice(0,3)) obj ; Object.create(x) | ; Object.isSealed(x) | ; Object.defineProperty(x,{c},{{value:{v},writable:true,enumerable:true,configurable:true}}) arr ; Object.defineProperty(x,x.length+{c}%5,{{value:{v},writable:true}}) arr ; Object.defineProperty(x,'length',{{value:{c}}}) arr ; (x.length=0,x) arr ; (x.length+={c}%9,x) arr ; Object.getOwnPropertySymbols(x) arr ; [...x.entries()].flat() arr ; Array.prototype.fill.call({{length:3}},{v}) obj ; Array.prototype.push.call(x,{v}) num ; Array.prototype.splice.call({{length:2,0:1}},{i},{c}) arr ; x.concat({{length:2,0:1,[Symbol.isConcatSpreadable]:true}}) arr""",
    "str": """x.at({i}) str ; x.charAt({i}) str ; x.charCodeAt({i}) num ; x.codePointAt({i}) num ; x.concat({s},{v}) str ; x.endsWith({s}) | ; x.endsWith({s},{i}) | ; x.includes({s}) | ; x.includes({s},{i}) | ; x.indexOf({s}) num ; x.indexOf({s},{i}) num ; x.isWellFormed() | ; x.lastIndexOf({s}) num ; x.lastIndexOf({s},{i}) num ;
        x.localeCompare({s}) num ; x.match({x}) | ; x.matchAll({x}) it ; x.padEnd({i}%400,{s}) str ; x.padStart({i}%400,{s}) str ; x.padStart({c}) str ; x.repeat({c}) str ; x.replace({x},{s}) str ; x.replace({s},{s}) str ; x.replace({x},(m,...r)=>`<${{m}}${{typeof r[0]}}>`) str ; x.replaceAll({x},{s}) str ; x.replaceAll({s},{s}) str ;
        x.search({x}) num ; x.slice({i}) str ; x.slice({i},{i}) str ; x.split({s}) arr ; x.split({x}) arr ; x.split({s},{c}) arr ; x.split('') arr ; x.startsWith({s}) | ; x.startsWith({s},{i}) | ; x.substr({i},{i}) str ; x.substring({i}) str ; x.substring({i},{i}) str ; x.toLowerCase() str ; x.toUpperCase() str ; x.toLocaleUpperCase() str ; x.toLocaleLowerCase() str ; x.toWellFormed() str ;
        x.trim() str ; x.trimEnd() str ; x.trimStart() str ; x.normalize() str ; x.normalize('NFC') str ; x.normalize('NFKC') str ; x.normalize('NFD') str ; x.normalize('NFKD') str ; x.trimLeft() str ; x.trimRight() str ; Uint8Array.fromHex(x) typ ; Uint8Array.fromBase64(x) typ ; new RegExp(x) | ; new RegExp({s},'g') | ; x.split(new RegExp(RegExp.escape(x.slice(0,1)))) arr ; Symbol(x).description str ; ({{[x]:1}}) obj ; new Set(x) set ; [...x] arr ; Array.from(x) arr ; x[{i}] | ; x.length num ; x+{v} str ; {v}+x str ; x<{s} | ; x=={v} | ; x==={s} | ; JSON.stringify(x) str ; JSON.parse(JSON.stringify(x)) str ; JSON.stringify({{a:x}}) str ; encodeURIComponent(x) str ; encodeURI(x) str ; decodeURIComponent(encodeURIComponent(x)) str ;
        btoa(x) str ; atob(btoa(x)) str ; new TextEncoder().encode(x) typ ; new TextDecoder().decode(new TextEncoder().encode(x)) str ; Buffer.from(x) typ ; Buffer.from(x).toString('hex') str ; Buffer.from(x).toString('base64') str ; Buffer.from(x,'latin1') typ ; parseInt(x) num ; parseInt(x,{c}) num ; parseFloat(x) num ; Number(x) num ; +x num ; Object.keys(x) arr ; Object.entries(x) arr ; Object.assign({{}},x) obj ; new Set(x) set ;
        ({x}).test(x) | ; ({x}).exec(x) | ; (()=>{{const r={x},o=[];let m,k=0;while((m=r.exec(x))&&k++<30){{o.push(m.index,m[0],m[1],r.lastIndex);if(!r.global&&!r.sticky)break;if(m[0]==='')r.lastIndex++}}return o}})() arr ; String.raw`a${{x}}\\n` str ; RegExp.escape(x) str ; new RegExp(RegExp.escape(x.slice(0,20)),'u').test(x) | ; x.split('').reverse().join('') str ; (()=>{{const o=[];for(const c of x)o.push(c);return o}})() arr ; (()=>{{const o=[];for(const i in x)o.push(i);return o}})() arr ; typeof x | ; new String(x) | ; x.valueOf() str ; BigInt(x) big ; Array.prototype.map.call(x,{f}) arr ; encodeURIComponent(x.at(-1)) str ; x.match({x})?.groups | ; structuredClone(x) str ; Symbol.iterator in Object(x) |""",
    "num": """x.toString() str ; x.toString({b}) str ; x.toFixed({d}) str ; x.toPrecision({d}) str ; x.toExponential({d}) str ; x.toLocaleString() str ; x+{n} | ; x-{n} num ; x*{n} num ; x/{n} num ; x%{n} num ; P(x**{n}) num ; x|{n} num ; x&{n} num ; x^{n} num ; x<<{n} num ; x>>{n} num ; x>>>{n} num ; ~x num ; -x num ; x<{n} | ; x>={n} | ; x=={n} | ; x==={n} | ; Object.is(x,{n}) | ;
        Math.abs(x) num ; Math.ceil(x) num ; Math.floor(x) num ; Math.round(x) num ; Math.trunc(x) num ; Math.sign(x) num ; Math.sqrt(x) num ; Math.fround(x) num ; Math.f16round(x) num ; Math.clz32(x) num ; Math.imul(x,{n}) num ; Math.max(x,{n}) num ; Math.min(x,{n},{n}) num ; P(Math.cbrt(x)) num ; P(Math.sin(x)) num ; P(Math.cos(x)) num ; P(Math.tan(x)) num ; P(Math.asin(x)) num ; P(Math.acos(x)) num ; P(Math.atan(x)) num ; P(Math.atan2(x,{n})) num ; P(Math.sinh(x)) num ; P(Math.cosh(x)) num ; P(Math.tanh(x)) num ; P(Math.asinh(x)) num ; P(Math.acosh(x)) num ; P(Math.atanh(x)) num ; P(Math.exp(x)) num ; P(Math.expm1(x)) num ; P(Math.log(x)) num ; P(Math.log2(x)) num ; P(Math.log10(x)) num ; P(Math.log1p(x)) num ; P(Math.pow(x,{n})) num ; P(Math.hypot(x,{n})) num ;
        Number.isInteger(x) | ; Number.isSafeInteger(x) | ; Number.isFinite(x) | ; isNaN(x) | ; parseInt(x) num ; Number.parseFloat(x) num ; String(x) str ; `${{x}}` str ; JSON.stringify(x) str ; BigInt(x) big ; BigInt.asIntN(8,BigInt(x)) big ; new Array(x) arr ; Array(x,{n}) arr ; new Date(x) date ; !x | ; x??{n} | ; x||{n} | ; x&&{n} | ; (()=>{{let y=x;return [y++,++y,y--,y+=2,y*=3,y%=7]}})() arr ; String.fromCharCode(x) str ; String.fromCodePoint(x) str ; [x].includes({n}) | ; new Uint8Array([x,{n}]) typ ; new Uint8ClampedArray([x,{n}]) typ ; new Float32Array([x]) typ ; new Int32Array([x]) typ ; x in [1,2,3] | ; 'abcdefgh'[x] | ; [9,8,7][x] |""",
    "obj": """Object.keys(x) arr ; Object.values(x) arr ; Object.entries(x) arr ; Object.getOwnPropertyNames(x) arr ; Object.assign(x,{{z:{v}}}) obj ; Object.assign({{a:1}},x,x) obj ; ({{...x,q:{v}}}) obj ; structuredClone(x) obj ; JSON.stringify(x) str ; JSON.stringify(x,null,'--') str ; JSON.stringify(x,['k1','k2',3]) str ; JSON.stringify(x,(k,v)=>k==='k1'?undefined:v) str ; JSON.parse(JSON.stringify(x)) obj ; JSON.parse(JSON.stringify(x),(k,v)=>Array.isArray(v)?v.length:v) obj ;
        Object.fromEntries(Object.entries(x)) obj ; new Map(Object.entries(x)) map ; Object.freeze(x) obj ; Object.isFrozen(Object.freeze(x)) | ; Object.seal(x) obj ; Object.preventExtensions(x) obj ; (x.k1={v},x) obj ; (delete x.k1,x) obj ; (delete x[3],x) obj ; (()=>{{'use strict';Object.freeze(x);x.k1=1;return x}})() obj ; (()=>{{const o=[];for(const k in x)o.push(k,x[k]);return o}})() arr ; (()=>{{const {{k0,k1:y={v},...z}}=x;return [k0,y,z]}})() arr ; x.k1 | ; x['k'+{c}] | ; x?.k1?.v | ; 'k1' in x | ; Object.hasOwn(x,'k1') | ;
        Object.getOwnPropertyDescriptor(x,'k0') obj ; Object.getOwnPropertyDescriptors(x) obj ; Object.defineProperty(x,'h',{{value:1}}) obj ; Object.defineProperties(x,{{p:{{get(){{return 5}},enumerable:true}},q:{{value:2}}}}) obj ; Object.create(x).k1 | ; Object.keys(Object.create(x)) arr ; Object.is(x,x) | ; x.toString() str ; String(x) str ; x+'' str ; Object.groupBy(Object.values(x),{f}) obj ; Object.getPrototypeOf(x)===Object.prototype | ; Object.entries(x).map(([k,v])=>k+v) arr ; typeof x | ; x=={v} | ; Array.from(x) arr ; x.k1?.toString() str""",
    "map": """x.get('k1') | ; x.get({v}) | ; x.has('k2') | ; x.set({v},{v}) map ; x.delete('k1') | ; (x.delete('k1'),x.set('k1',1),x) map ; x.size num ; [...x] arr ; [...x.keys()] arr ; [...x.values()] arr ; x.entries() it ; x.keys() it ; (()=>{{const o=[];x.forEach((v,k,m)=>o.push(k,v,m.size));return o}})() arr ; new Map(x) map ; structuredClone(x) map ; Object.fromEntries(x) obj ; (x.clear(),x) map ; JSON.stringify(x) str ; x.getOrInsert('k1',{v}) | ; x.getOrInsert('new',{v}) | ; x.getOrInsertComputed('new2',k=>k+1) | ;
        (()=>{{const o=[];for(const [k,v] of x){{o.push(k);if(o.length<9)x.delete('k'+(o.length+1));if(o.length===3)x.set('late',1)}}return o}})() arr ; Array.from(x,([k,v])=>k) arr ; x.toString() str ; new Map([...x].reverse()) map ; new Set(x.keys()) set ; x.set(NaN,1).get(NaN) | ; x.set(-0,'z').get(0) |""",
    "set": """x.has({v}) | ; x.add({v}) set ; x.delete({v}) | ; (x.delete({v}),x.add({v}),x) set ; x.size num ; [...x] arr ; x.values() it ; x.entries() it ; x.keys() it ; x.union(new Set({a})) set ; x.intersection(new Set({a})) set ; x.difference(new Set({a})) set ; x.symmetricDifference(new Set({a})) set ; x.isSubsetOf(new Set({a})) | ; x.isSupersetOf(new Set({a})) | ; x.isDisjointFrom(new Set({a})) | ; (()=>{{const o=[];x.forEach((v,k)=>o.push(v===k,v));return o}})() arr ; new Set(x) set ; structuredClone(x) set ; (x.clear(),x) set ; JSON.stringify(x) str ;
        (()=>{{const o=[];for(const v of x){{o.push(v);if(o.length<5){{x.delete(v);x.add(v)}}}}return o}})() arr ; Array.from(x,{f}) arr ; Math.max(...x) num ; x.union(new Map([[1,2]])) set""",
    "typ": """x.at({i}) | ; x.copyWithin({i},{i}) typ ; x.copyWithin({i},{i},{i}) typ ; x.entries() it ; x.every({p}) | ; x.fill({m}) typ ; x.fill({m},{i},{i}) typ ; x.filter({p}) typ ; x.find({p}) | ; x.findIndex({p}) num ; x.findLast({p}) | ; x.findLastIndex({p}) num ; x.includes({m}) | ; x.includes({m},{i}) | ; x.indexOf({m}) num ; x.indexOf({m},{i}) num ; x.join({s}) str ; x.lastIndexOf({m}) num ; x.lastIndexOf({m},{i}) num ; x.map(v=>v) typ ; x.map((v,i)=>i*3.7) typ ; x.map((v,i)=>-i) typ ; x.reduce({r}{z}) | ; x.reduceRight({r}{z}) | ; x.reverse() typ ;
        (x.set([1,2.5,300],{c}),x) typ ; (x.set(x.subarray(0,3),1),x) typ ; x.slice({i}) typ ; x.slice({i},{i}) typ ; x.some({p}) | ; x.sort() typ ; x.sort((a,b)=>a>b?-1:a<b?1:0) typ ; x.subarray({i}) typ ; x.subarray({i},{i}) typ ; (x.subarray(1,4).fill(9),x) typ ; x.toReversed() typ ; x.toSorted() typ ; x.with({i},{m}) typ ; x.toString() str ; x.toLocaleString() str ; x.length num ; x.byteLength num ; [...x] arr ; Array.from(x) arr ; Array.from(x,{f}) arr ; new Uint8Array(x.buffer) typ ; new Float64Array(x) typ ; new Uint8ClampedArray(x) typ ; new Int8Array(x) typ ; new Float32Array(x) typ ; new Uint32Array(x) typ ; x.buffer.slice({i},{i}) | ; structuredClone(x) typ ; JSON.stringify(x) str ; Object.keys(x) arr ; (x[{i}]={m},x) typ ; x[{i}] | ; new DataView(x.buffer).getInt16({c}) | ; new DataView(x.buffer).getFloat32({c},true) | ; new DataView(x.buffer).getUint32({c}) | ; new DataView(x.buffer).getFloat16({c},true) | ; new DataView(x.buffer).getBigInt64({c}) | ;
        (()=>{{const d=new DataView(x.buffer);d.setInt16(0,{n});d.setFloat32(4,{n},true);d.setUint8({c},{n});return x}})() typ ; (()=>{{const o=[];for(const v of x)o.push(v);return o}})() arr ; (()=>{{const o=[];for(const v in x)o.push(v);return o}})() arr ; Buffer.from(x.buffer).toString('hex') str ; x.constructor.from([1,2,'3',NaN]) typ ; x.constructor.of(1.5,-1,257) typ ; Math.max(...x) num ; Object.entries(x) arr ; Array.prototype.concat.call([],x) | ; Object.assign([],x) arr ; new Set(x) set ; ArrayBuffer.isView(x) | ; x.toHex?.() | ; x.toBase64?.() | ; Buffer.concat([Buffer.from(x.buffer),Buffer.from('é')]) typ""",
    "it": """x.toArray() arr ; [...x] arr ; x.next() obj ; x.map({f}) it ; x.filter({p}) it ; x.take({c}) it ; x.drop({c}) it ; x.flatMap(v=>[v,v]) it ; x.reduce({r}{z}) | ; x.some({p}) | ; x.every({p}) | ; x.find({p}) | ; (()=>{{const o=[];x.forEach((v,i)=>o.push(i,v));return o}})() arr ; Array.from(x) arr ; new Set(x) set ; (x.next(),x.next(),x) it ; (()=>{{for(const v of x)return v}})() | ; x.take(3).toArray() arr ; x.drop(2).take(2).toArray() arr ; (()=>{{const [p,q]=x;return [p,q,[...x]]}})() arr ; x.toString() str ; Math.max(...x) num""",
    "date": """x.getTime() num ; x.toISOString() str ; x.toJSON() str ; x.getUTCFullYear() num ; x.getUTCMonth() num ; x.getUTCDate() num ; x.getUTCDay() num ; x.getUTCHours() num ; x.getHours() num ; x.getMinutes() num ; x.getMilliseconds() num ; x.setUTCMonth({c}) num ; x.setUTCDate({n}) num ; x.setFullYear(2000,{c},{c}) num ; x.setHours({c},{n}) num ; x.setTime({n}) num ; x.setMinutes({n}) num ; x.toUTCString() str ; x.toDateString() str ; x.toTimeString() str ; String(x) str ; +x num ; x-new Date(5) num ; x+1 str ; JSON.stringify(x) str ; structuredClone(x) date ; new Date(x) date ; x.getTimezoneOffset() num ; Date.UTC(x.getUTCFullYear(),{c},{c}) num ; Date.parse(x.toISOString()) num ; x>new Date(0) |""",
    "big": """x.toString() str ; x.toString(16) str ; x+3n big ; x*-7n big ; x/3n big ; x%5n big ; x**3n big ; -x big ; x<<5n big ; x>>2n big ; x&255n big ; x|1n big ; x^6n big ; ~x big ; Number(x) num ; x<{n} | ; x=={n} | ; x>2n | ; BigInt.asUintN(13,x) big ; BigInt.asIntN(13,x) big ; typeof x | ; String(x) str ; `${{x}}` str ; x+1 | ; JSON.stringify(x) | ; x.toLocaleString() str ; !x | ; [x].includes(3n) | ; Object(x)==x |""",
}
CALLS = {kind: [tuple(part.strip().rsplit(" ", 1)) for part in re.split(r"\s+;\s+", text)] for kind, text in CALLS.items()}

# Whole programs, over a size and random parts.
WHOLE = [
    "const o=[];for(let i=0;i<{N};i++){{if(i%3===0)continue;if(i>50)break;o.push(i)}}return o",
    "const o=[];outer:for(let i=0;i<5;i++)for(let j=0;j<5;j++){{if(j===3)continue outer;if(i===3)break outer;o.push(i*j)}}return o",
    "const g=G({N});const o=[g.next().value];o.push(g.return('r').value,g.next().done);return o",
    "const g=(function*(){{try{{const a=yield 1;yield a*2}}catch(e){{yield 'c'+e}}finally{{yield 'f'}}}})();return [g.next(),g.next({n}),g.throw('t'),g.next(),g.next()]",
    "function* a(){{yield* [1,2];return 3}}function* b(){{const r=yield* a();yield r}}return [...b(),...G({N}%9)]",
    "const o=[];const p=[1,2,3].map(async x=>{{await null;o.push(x);return x*{n}}});o.push('s');return [await Promise.all(p),o]",
    "let r;let p=new Promise(q=>r=q);for(let i=0;i<{N}%5000;i++)p=p.then(x=>x+1);r({c}|0);return await p",
    "let r;let p=new Promise((_,q)=>r=q);for(let i=0;i<{N}%3000;i++)p=p.then(x=>x+1);r({v});try{{return await p}}catch(e){{return ['c',e]}}",
    "const w=[],o=[];const f=async i=>{{const v=await new Promise(r=>w.push(r));for(let k=0;k<20;k++)({{k}});o.push(v+i)}};const all=[];for(let i=0;i<{N}%900;i++)all.push(f(i));for(let i=0;i<9000;i++)({{i}});await null;while(w.length)w.pop()(1);await Promise.all(all);return o",
    "const {{promise,resolve,reject}}=Promise.withResolvers();const o=promise.then(x=>[x],e=>['e',e]);for(let i=0;i<{N}%5000;i++)[i];(i=>i?resolve:reject)({c})({v});return await o",
    "function f(){{const a=()=>arguments[0];for(let i=0;i<{N}%9000;i++)({{i}});return [a(),arguments.length,arguments]}}return f({v},{v})",
    "async function f(){{await 0;const n=arguments.length;for(let i=0;i<{N}%9000;i++)[i];await 0;return [n,arguments[1]]}}return await f(1,{v})",
    "const f=[];for(let i=0;i<{N}%5000;i++)f.push(()=>i);let t=0;for(const g of f)t+=g();return [t,f.length&&f.at(-1)()]",
    "function* g(){{let i=0;try{{while(true)yield {{i:i++}}}}finally{{i=-1}}}}const o=[];for(const x of g()){{o.push(x);if(o.length>{N}%2000)break}}return o",
    "const b=Buffer.from([1,2,250,4,5,6,127,8,9,200,11,12]);return [b.{R}({c}),b.{R}(0)]", "const b=Buffer.alloc(16);const r=b.{W}({n},{c});return [r,b]", "const b=Buffer.alloc(16);return [b.{L}({n},{c},3),b.{L}(5,1,6),b,b.{Q}(1,6),b.{Q}({c},2)]", "const b=Buffer.alloc(16);return [b.{B}(BigInt({n}),{c}),b]", "const b=Buffer.from({t}).subarray(0,48);return [b.swap16(),b.swap32()]",
    "const a=Buffer.from({t}),b=Buffer.from({s}+'');return [a.equals(b),a.copy(b,{c},{i},{i}),b,a.indexOf(b),b.write({s}+'',{c}),Buffer.isBuffer(a),Buffer.isEncoding({s}),Buffer.concat([a,b],{c}*9)]",
    "const d=new DataView(new ArrayBuffer(24),{c});d.set{V}({c},{n},true);d.set{V}(8,{n});return [d.get{V}(8),d.get{V}({c},true),d.get{V}(9),d.byteLength,d.byteOffset]", "const u=new Uint8Array(8);return [u.setFromHex('0aff'),u.setFromBase64('AQID'),u,u.toHex(),u.toBase64(),Uint8Array.BYTES_PER_ELEMENT]",
    "const e=new TextEncoder(),u=new Uint8Array({c}*3);return [e.encodeInto({t},u),u,e.encoding,new TextDecoder('utf-8',{{fatal:true}}).fatal]", "return new TextDecoder('utf-8',{{fatal:{v}}}).decode(new Uint8Array([97,195,169,240,159,152,195]))",
    "const u=new URL({s}+'','http://u:p@h.x:8080/a/b?q#f');return [u.href,u.origin,u.protocol,u.username,u.password,u.hostname,u.port,URL.canParse({s}+'')]", "const u=new URL('http://h/a');u.pathname={s};u.search={s};u.hash={s};u.port={n};u.host='z.y:9';return u.href",
    "const h=new Headers([['set-cookie','a=1'],['Set-Cookie','b=2'],['x',{s}+'q']]);h.delete('X');return [h.getSetCookie(),[...h.keys()],[...h.values()]]",
    "const d=new Date({n});const r=d.{E}({n},{c});return [r,d.getTime()]", "const d=new Date(1582934400123+{n}*1);return [d.getFullYear(),d.getMonth(),d.getDate(),d.getDay(),d.getSeconds(),d.getUTCMinutes(),d.getUTCSeconds(),d.getUTCMilliseconds(),d.toUTCString(),d.toString()]",
    "const f=function(a,b,c){{return [this,a,b,c,arguments.length]}};const g=f.bind({v},{v});return [g(1),g.name,g.length,g.bind(null,{v})(2),f.call({v},1),f.apply({v},[1,2])]", "const s=Symbol({s}),o={{[s]:1,a:2}};return [Object.getOwnPropertySymbols(o).length,s.toString(),JSON.stringify(o),o[s],Symbol.for('x')===Symbol.for('x'),Symbol.keyFor(Symbol.for('x'))]",
    "const r=new RegExp({s},{g});return [r.source,r.flags,r.global,r.ignoreCase,r.multiline,r.dotAll,r.unicode,r.sticky,r.hasIndices,r.unicodeSets,String(r),r.exec({t})]", "return [Error.isError({v}),new AggregateError([{v}],{s}).errors,new TypeError({s}).toString()]",
    "const o={{}};o[{s}]=1;o[{t}]=2;o['\\ud83d']=3;delete o[{s}];return [o,{s} in o,Object.keys(o).length]", "const m=new Map();for(const k of {a})m.set(k,m.size);return [m,m.get({v})]", "const a={a};a.length={N};a.sort();return a", "const a={a};a[a.length+{c}]={v};a.reverse();return a",
    "const a={a};Object.defineProperty(a,'length',{{writable:false}});try{{a.push(1)}}catch(e){{return [e.name,a]}}return a", "const o={{get a(){{return {v}}},set a(v){{this.b=v}}}};o.a={v};const c={{...o}};return [c,o.a,Object.getOwnPropertyDescriptor(o,'b')]",
    "const s={t};let o='';for(let i=0;i<s.length;i+=1+{N}%97)o+=s.slice(i,i+2)+'|';return o", "return JSON.stringify({{[{s}]:{t},b:[{s}]}})", "return JSON.parse(JSON.stringify({a}),(k,v)=>Array.isArray(v)&&k?v.length:v)", "return [{t}<{t},{t}==={t},{t}.localeCompare({t}),[{t},{t},{t}].sort()]",
    "const o=[];Promise.resolve().then(()=>o.push(1));await null;o.push(2);await Promise.resolve();o.push(3);return o",
    "return await Promise.race([new Promise(()=>{{}}),Promise.resolve({v}),1])",
    "return await Promise.any([Promise.reject(1),Promise.resolve({v})])",
    "try{{await Promise.any([Promise.reject(1),Promise.reject({v})])}}catch(e){{return [e.name,e.errors]}}",
    "async function* g(){{for(let i=0;i<{N}%40;i++){{await null;yield i}}}}const o=[];for await(const x of g())o.push(x);return o",
    "const o=[];for await(const x of [Promise.resolve(1),{v},3])o.push(x);return o",
    "try{{await (async()=>{{throw new RangeError('r')}})()}}catch(e){{return [e.name,e.message]}}finally{{}}",
    "const {{promise,resolve}}=Promise.withResolvers();resolve({v});return await promise",
    "return await Promise.resolve({v}).then(x=>[x]).catch(()=>0).finally(()=>5)",
    "class P{{constructor(a){{this.a=a}}get d(){{return this.a*2}}set d(v){{this.a=v}}static s(x){{return new this(x)}}toString(){{return 'P'+this.a}}}}class Q extends P{{get d(){{return super.d+1}}m(){{return super.toString()+'!'}}}}const q=Q.s({n});q.d=4;return [q.d,q.m(),`${{q}}`,q instanceof P,Object.keys(q)]",
    "const o={{a:{v},get b(){{return this.a}},['c'+1]:2,3:4}};const {{a,b,...r}}=o;return [a,b,r,JSON.stringify(o)]",
    "const f=(a,b={v},...c)=>[a,b,c];return [f(),f(1),f(1,undefined,3),f(...A({N}%50,'int')),f.length]",
    "switch({v}){{case 1:return 'one';case 'a':case null:return 'a-null';default:return 'other'}}",
    "return [typeof {v},!{v},{v}??'n',{v}||'o',{v}&&'a',{v}==={v},{v}=={v},{v}<{v},{v}+{v}]",
    "return [{n}+{v},{n}-{v},{n}*{v},{n}<{v},{n}=={v},{v}>={n},[{n}]=={v},String({v})+{n}]",
    "const a={a};const b=a;b.push(1);return [a===b,a.length,a.at(-1),[...a].length]",
    "let s='';for(let i=0;i<{N};i++)s+={e}(i);return s",
    "let s={s};for(let i=0;i<{N}%3000;i++)s=i%2?s+i:i+s;return s",
    "const p=[];for(let i=0;i<{N};i++)p.push(W[i%10]);return p.join({s})",
    "const a=A({N},'int');let t=0;for(const x of a)t+=x;for(let i=a.length;i--;)t-=a[i]*2;return t",
    "const a={a};const o=[];while(a.length&&o.length<200)o.push(o.length%2?a.pop():a.shift());return [o,a]",
    "const m=new Map();for(let i=0;i<{N};i++)m.set(i%7===0?{e}(i):i%50,i);return m",
    "const o={{}};for(let i={N};i--;)o[i%60]=(o[i%60]||0)+i;return o",
    "const o=O({N}%600,'int');for(const k in o)if(o[k]%3===0)delete o[k];return o",
    "const a={a};a.x=1;a[-1]=2;a['01']=3;return [Object.keys(a).slice(-3),a.length,JSON.stringify(a).length]",
    "const a={a};a.length=Math.min(a.length,{c}>>>0);a[a.length+3]='e';return a",
    "const a={a};const f=Object.freeze(a);try{{f.push(1)}}catch(e){{return [e.name,f.length]}}return f.length",
    "try{{null.x}}catch(e){{return e.name}}", "try{{({v})()}}catch(e){{return e.name}}", "try{{({v}).foo.bar}}catch(e){{return e.name}}",
    "return JSON.parse('[1,2.5e3,\"\\\\u00e9\\\\n\",{{\"a\":null}},true,-0,1e400]')", "return JSON.parse({s})", "return JSON.stringify([{v},{v},{{a:{v},b:{v}}}])", "return JSON.stringify({{a:[],b:{{}},c:{a}}},null,{c})",
    "return JSON.stringify({{toJSON(){{return {v}}}}})", "return JSON.parse('{{\"a\":{{\"b\":[1,2]}}}}',function(k,v){{return k==='b'?[this===v,v.length]:v}})",
    "return [parseInt({n}),parseFloat({n}),Number({n}),Number({v})]", "return [Number({s}),parseInt({s},16),isNaN({v}),isFinite({n})]",
    "const d=new Date({n});return [d,isNaN(d)]", "return Date.parse(['2020-0',{c},'-1',{c},'T0',{c},':00:00Z'].join(''))", "return [new Date(2020,{c},{n}).getTime(),Date.UTC(1999,{n},{c})]", "return new Date({s})",
    "const u=new URL('https://a.b:81/p/q?x=1&y='+encodeURIComponent({s})+'#h');return [u.href,u.host,u.pathname,u.search,u.hash,u.searchParams.get('y')]",
    "const p=new URLSearchParams({{a:{s},b:'2'}});p.append('a','3');p.delete('b');return [p.toString(),p.getAll('a'),p.has('b'),[...p]]", "return new URLSearchParams('a=1&a=2&b=%C3%A9+x').toString()",
    "return [Buffer.from({s}).toString('base64'),Buffer.from('aGk=','base64').toString(),Buffer.alloc({N}%300,{s}+'q').toString('hex')]", "return Buffer.compare(Buffer.from({s}+''),Buffer.from({s}+''))",
    "const h=new Headers({{'X-A':'1'}});h.append('x-a','2');h.set('b',{s}+'v');return [h.get('X-a'),h.has('B'),[...h]]",
    "const w=new WeakMap(),k={{}};w.set(k,{v});return [w.get(k),w.has({{}}),w.delete(k),w.has(k)]",
    "const c={a};const d=structuredClone({{c,m:new Map([[1,c]]),s:new Set([c.length]),d:new Date(5),r:/x/g}});return [d.c,d.m,d.s,d.d,d.r]",
    "function f(){{return [arguments.length,[...arguments],arguments[0]]}}return f(...{a})", "const o={{}};o[{v}]=1;o[{n}]=2;return Object.keys(o)", "let x={v};x+={v};let y={n};y+={v};return [x,y]",
    "const e=new Error({s},{{cause:{v}}});return [e.message,e.cause,String(e),e instanceof Error]", "return [...{a}.entries()].map(([i,v])=>i).length",
    "const r={x};return [r.source,r.flags,r.test({t}),r.lastIndex,r.test({t}),r.lastIndex]", "return {t}.replace({x},'[$&|$1|$`|$\\'|$<n>|$$]')", "return [...{t}.matchAll({x})].map(m=>[m.index,...m])", "return {t}.split({x},{c})",
    "const a={a},b={a};return a.concat(b).length===a.length+b.length", "const a={a};const b=a.map(x=>x);return JSON.stringify(a)===JSON.stringify(b)", "const a={a};a.splice({i},{c},...{a});return a", "const a={a};a.unshift(...{a});return a", "const a={a};return [a.indexOf(a[a.length-1]),a.includes(a[0]),a.lastIndexOf(a[0])]",
    "const x=[{n},{n},{n},{n},{n}];return x.sort()", "const x=[{n},{n},{n},{n}];return [Math.max(...x),Math.min(...x),x.join()]", "const x=[{v},{v},{v},{v},{v}];return [x.sort(),x.indexOf({v}),x.includes({v})]",
    "const s=[];for(const [k,v] of Object.entries(O({N}%300,{K})))s.push(k);return s", "const t=new {C}({N});for(let i=0;i<t.length;i++)t[i]=i;return [t.subarray({i},{i}),t.slice({i}),t.at({i}),t.length]", "const b=new ArrayBuffer(16);new {C}(b,8)[0]={n};return [new Uint8Array(b),b.slice(7,10)]",
    "const d=new DataView(new ArrayBuffer(16));d.setFloat64(0,{n});d.setBigInt64(8,-5n,true);return [d.getUint8(0),d.getFloat64(0),d.getUint16(8),d.getInt32(0,true),d.getBigUint64(8)]",
    "const o={{valueOf(){{return {n}}},toString(){{return 'ts'}}}};return [o+1,`${{o}}`,o*2,o<5,[o]+'']", "const o={{[Symbol.toPrimitive](h){{return h}}}};return [`${{o}}`,o+'',[][o]]", "const it={{*[Symbol.iterator](){{yield 1;yield {v}}}}};return [...it,Array.from(it),new Set(it).size,Math.max(...it)]",
    "let n=0;const a={a};a.forEach(function(x){{n+=this.k}},{{k:2}});return n", "return [].concat({v},[{v}],[[{v}]])", "return Array.from({{length:{c},0:'a',1:{v}}})", "return [1,2,3,4,5].copyWithin({i},{i},{i})", "return [..."'"{0,1}"'".repeat({N}%99)].join('')", "return P(((a,b)=>a**b)({n},{n}))", "return [{n}>>>0,{n}|0,{n}<<{c},{n}>>{c}]",
]

# Differences on purpose. Each rule: a reason, what the program must contain, and which kinds of difference it covers.
KNOWN = [
    ("Math.* last digits come from another library", r"Math\.(a?(sin|cos|tan)h?|atan2|exp|expm1|log\w*|pow|cbrt|hypot)\b|\*\*", "digits", ""),
    ("toLocaleString is en-US text, as in Node", r"toLocaleString", "groups", ""),
    ("Buffer.from takes an ArrayBuffer, as in Node", r"Buffer\.from\(", "refused", r"^!Received an ArrayBuffer"),
    ("in Node a (?-i:) group changes what \\P{} and [^] mean after it; here, as the standard says, it does not", r"\(\?-i:.*(\\\\P\{|\[\^).*'\w*i\w*v\w*'", "values", ""),
    ("single characters in \\q{} ignore case like any other, as the standard says", r"\(\?i[^)]*\\\\q\{|\\\\q\{.*'\w*i\w*v\w*'", "values", ""),
    ("ſ and the Kelvin sign are letters to \\b and \\B under iu and iv, as the standard says", r"\\\\[bB].*'\w*i\w*[uv]\w*'.*[\u017f\u212a]", "values", ""),
    ("arrays stop at 500,000 elements", r"1e9|2\*\*|6553[567]|70000|100000|1e15|4294967295|2147483648|999999999", "refused", r"!Invalid array length"),
    ("arrays stop at 500,000 elements", r"1e9|2\*\*|1e15|4294967295|2147483648|999999999", "refused", r"!Too many entries in the iterable"),
]
SMALL = [0, 1, 1, 2, 3, 5, 8, 12, 31, 32, 33]
MEDIUM = [63, 64, 65, 100, 255, 256, 257, 1023, 1024, 1025, 1500]
LARGE = [4095, 4096, 4097, 9000, 16384, 65535, 65536, 65537, 70000, 100000]
TIERS = [(SMALL, 60, 0.70), (MEDIUM, 25, 0.24), (LARGE, 6, 0.06)]


class Maker:
    def __init__(self, rng, sizes):
        self.rng, self.sizes = rng, sizes

    def size(self):
        return self.rng.choice(self.sizes if self.rng.random() < 0.85 else SMALL)

    def base(self, kind):
        r, n = self.rng, self.size()
        if kind == "arr": return f"{r.choice(BASES)}({n},'{r.choice(ELEMENTS)}')"
        if kind == "str": return f"S({n},'{r.choice(SCRIPTS)}')"
        if kind == "num": return f"({r.choice(NUMBER)})"
        if kind == "obj": return f"O({min(n, 5000)},'{r.choice(ELEMENTS)}')"
        if kind == "map": return f"M({min(n, 20000)},'{r.choice(ELEMENTS)}')"
        if kind == "set": return f"U({min(n, 20000)},'{r.choice(ELEMENTS)}')"
        if kind == "typ": return f"Y({r.choice(KINDS)},{n})" if r.random() < 0.93 else f"YB(BigInt64Array,{n})"
        if kind == "it": return r.choice([f"G({min(n, 5000)})", f"A({n},'int').values()", f"M({min(n, 900)},'str').entries()", f"S({min(n, 900)},'emoji')[Symbol.iterator]()"])
        if kind == "date": return f"new Date({r.choice(['0', '1e12', '-1', '1709164800000', '951782400000', '-62198755200000', 'NaN', '2020,1,29,12', '8.64e15', '1583020799999'])})"
        return f"({r.choice(['0n', '1n', '-7n', '255n', '2n**64n', '-(2n**70n)', '123456789012345678901234567890n'])})"

    def fill(self, text):
        r = self.rng
        pick = {"i": INDEX, "c": COUNT, "v": VALUE, "s": TEXT, "f": MAPPER, "p": TEST, "o": ORDER, "r": FOLD, "z": START, "x": PATTERN, "n": NUMBER, "C": KINDS, "b": ["2", "8", "10", "16", "36", "3", "37", "undefined"],
                "d": ["0", "1", "2", "5", "20", "21", "50", "100", "101", "undefined", "-1"], "m": NUMBER, "R": READS, "W": WRITES, "B": BIG_WRITES, "V": VIEWS, "E": SETTERS, "g": ["''", "'g'", "'gi'", "'u'", "'dgm'", "'sy'", "'v'", "'gg'", "undefined"], "L": ["writeUIntLE", "writeUIntBE", "writeIntLE", "writeIntBE"], "Q": ["readUIntLE", "readUIntBE", "readIntLE", "readIntBE"]}

        def part(m):
            k = m[1]
            if k in pick:
                chosen = r.choice(pick[k])
                return f"({chosen})" if k in "ivnm" and chosen[0] in "-{" else chosen
            if k == "a": return self.base("arr")
            if k == "t": return self.base("str")
            if k == "N": return str(self.size())
            if k == "K": return f"'{r.choice(ELEMENTS)}'"
            if k == "e": return "el." + r.choice(ELEMENTS)
            raise KeyError(k)
        return re.sub(r"\{([a-zA-Z])\}", part, text.replace("{{", "\0").replace("}}", "\1")).replace("\0", "{").replace("\1", "}")

    def pattern(self, depth, v, u):
        """A random regular expression, mostly valid."""
        r = self.rng
        def atom(d):
            k = r.random()
            if k < 0.42: return r.choice(["a", "b", "c", "A", "K", "1", "_", "-", " ", "é", "É", "ß", "s", "k", "😀", "\\u00e9", "\\x61", "\\n", "\\ud83d", "\\ude00"])
            if k < 0.58: return r.choice([".", "\\d", "\\D", "\\w", "\\W", "\\s", "\\S", "\\v", "\\t", "\\0", "\\cA", "\\/", "\\-" if not u else "\\.", "\\p{L}" if u else "\\p", "\\P{Lu}" if u else "\\a", "\\u{1f600}" if u else "\\u{2}"])
            if k < 0.72: return self.members(d, v, u)
            if k < 0.78: return r.choice(["^", "$", "\\b", "\\B"])
            if k < 0.83 and self.groups: return f"\\{r.randint(1, max(1, self.groups))}"
            if k < 0.85: return "\\k<n>"
            if d <= 0: return "a"
            head = r.choice(["(", "(", "(", "(?:", "(?:", "(?=", "(?!", "(?<=", "(?<!", "(?<n>", "(?i:", "(?-i:"])
            if head in ("(", "(?<n>"): self.groups += 1
            return head + self.pattern(d - 1, v, u) + ")"
        def term():
            return atom(depth) + (r.choice(["*", "+", "?", "{2}", "{1,2}", "{0,1}", "{0}", "{2,}", "*?", "+?", "??", "{1,2}?"]) if r.random() < 0.3 else "")
        return "|".join("".join(term() for _ in range(r.choice([0, 1, 1, 2, 2, 3]))) for _ in range(r.choice([1, 1, 1, 2, 3])))

    def members(self, depth, v, u):
        r = self.rng
        one = lambda: r.choice(["a", "b", "k", "K", "S", "1", "_", "é", "ß", "😀", "\\n", "\\b", "\\v", "\\-", "\\]", "\\u212a", "\\ud83d", "\\ude00", "\\x41", "." , "$", "^" if not v else "\\^"])
        def item():
            k = r.random()
            if k < 0.2: return r.choice(["a-c", "A-Z", "0-9", "é-ü", "\\0-\\x7f", "😀-😎", "\\ud800-\\udfff", "z-a", "a-z"])
            if k < 0.35: return r.choice(["\\d", "\\D", "\\w", "\\W", "\\s", "\\S"] + (["\\p{Ll}", "\\P{L}"] if u else []))
            if v and k < 0.5 and depth > 0: return self.members(depth - 1, v, u)
            if v and k < 0.55: return r.choice(["\\q{ab|c}", "\\q{a}", "\\q{|é}"])
            return one()
        if v and r.random() < 0.3:
            op = r.choice(["--", "&&"])
            body = op.join((lambda i: i if "-" not in i[1:-1] or i[0] == "[" else f"[{i}]")(item()) for _ in range(r.choice([2, 2, 3])))
        else:
            body = "".join(item() for _ in range(r.choice([0, 1, 2, 2, 3])))
        return "[" + r.choice(["", "", "^"]) + body + "]"

    def expression(self):
        r = self.rng
        mode = r.choice(["", "", "", "u", "u", "v"])
        self.groups = 0
        made = self.pattern(2, mode == "v", bool(mode))
        flags = "".join(f for f in "dgimsy" if r.random() < (0.5 if f == "g" else 0.25)) + mode
        text = "".join(r.choice(["a", "b", "c", "ab", "A", "K", "\u212a", "ſ", "s", "S", "1", "_", "-", " ", "\\n", "\\r", "\\v", "\\u2028", "é", "É", "e\u0301", "ß", "ẞ", "😀", "\\ud83d", "\\ude00"]) for _ in range(r.choice([0, 1, 3, 6, 10])))
        lit = json.dumps(made, ensure_ascii=False)
        return (f"const r=new RegExp({lit},'{flags}'),t='{text}';const m=r.exec(t);const at=r.lastIndex;r.lastIndex=0;"
                "return [m&&[...m],m&&m.index,at,m&&m.groups&&{...m.groups},m&&m.indices,t.replace(r,(...a)=>'<'+a.slice(0,-1).join('|')+'>'),t.split(r),t.search(r),r.source]")

    def program(self):
        r = self.rng
        if r.random() < 0.12: return self.expression()
        if r.random() < 0.17: return self.fill(r.choice(WHOLE))
        kind = r.choices(["arr", "str", "num", "obj", "map", "set", "typ", "it", "date", "big"], [40, 18, 9, 7, 5, 5, 10, 5, 2, 1])[0]
        lines = [f"let x={self.base(kind)};const w=x"]
        for _ in range(r.choice([1, 2, 2, 3, 3, 4])):
            call, gives = r.choice(CALLS[kind])
            lines.append("x=" + self.fill(call))
            if gives == "|": break
            kind = gives
        return ";".join(lines) + ";return typeof w==='object'&&w!==x&&typeof w.next!=='function'?[x,w]:x"


def script(programs):
    body = [PRELUDE]
    for p in programs:
        make = "async()=>" if "await" in p or "async" in p else "()=>"
        body.append(f"try{{out.push(D({'await ' if make[0] == 'a' else ''}({make}{{{p}}})()))}}catch(e){{R(e)}}")
    return "\n".join(body) + "\nreturn out"


def run(binary, root, programs):
    """One answer per program. A stop no program can catch is narrowed down to the one that caused it."""
    if binary == "node":
        source = "const f=async()=>{" + script(programs) + "};f().then(v=>console.log(JSON.stringify(v)),e=>{console.error(String(e));process.exit(1)})"
        done = subprocess.run(["node", "--stack-size=4000", "-"], input=source.encode("utf8", "surrogatepass"), capture_output=True, env={**os.environ, "TZ": "UTC"})
        text = done.stdout
        if done.returncode == 0: return json.loads(text)
    else:
        try:
            done = subprocess.run([binary, "--root", root, "script", "-", "--dry-run"], input=script(programs).encode(), capture_output=True, env={**os.environ, "TZ": "UTC"}, timeout=15)
        except subprocess.TimeoutExpired:
            if len(programs) == 1: return [["!!", "ran for 15 s"]]
            with ThreadPoolExecutor(4) as pool: return [x[0] for x in pool.map(lambda p: run(binary, root, [p]), programs)]
        if done.returncode == 0:
            answers = json.loads(done.stdout)["result"]
            if len(answers) == len(programs): return answers
    if len(programs) > 1:
        half = len(programs) // 2
        return run(binary, root, programs[:half]) + run(binary, root, programs[half:])
    said = done.stderr.decode("utf8", "replace").strip()
    return [["!!", said[:300] if done.returncode == 1 else f"exit {done.returncode}: {said[:300]}"]]


def close(a, b):
    """Equal but for the last digits of a number."""
    if isinstance(a, list) and isinstance(b, list): return len(a) == len(b) and all(map(close, a, b))
    if isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool): return a == b or math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-300)
    if isinstance(a, str) and isinstance(b, str) and a != b:
        x, y = (re.split(r"(-?\d+\.\d{6,}(?:e[-+]\d+)?)", t) for t in (a, b))
        return len(x) == len(y) and all(p == q or (i % 2 and math.isclose(float(p), float(q), rel_tol=1e-12)) for i, (p, q) in enumerate(zip(x, y)))
    return a == b


LIMITS = ("ran for 15 s", "StepExceeded", "TimeoutExceeded", "MemoryLimitExceeded", "ObjectLimitExceeded", "StringLimitExceeded", "ResultLimitExceeded")


def judge(program, want, got):
    """What kind of difference this is, and the reason if it is a known one."""
    if json.dumps(want) == json.dumps(got): return "same", ""
    if isinstance(want, list) and want[:1] == ["!!"] and "ParseError" in want[1]: return "broken", ""
    threw = [isinstance(x, list) and x[:1] in (["!"], ["!!"]) for x in (want, got)]
    if threw[0] and want[0] == "!!" and any(k in want[1] for k in LIMITS): return "known", "the reference's own limit"
    for reason, pattern, what, message in KNOWN:
        if not re.search(pattern, program): continue
        if what == "any" or what == "digits" and close(want, got) or what == "values" and not any(threw): return "known", reason
        if what == "groups" and json.dumps(want) == re.sub(r"(?<=\d),(?=\d{3})", "", json.dumps(got)): return "known", reason
        # One side refused: the message must be the reference's (^!) or this build's (!).
        side = want if message.startswith("^") else got
        if what == "refused" and any(threw) and isinstance(side, list) and side[:1] == ["!"] and message.lstrip("^!") in side[2]: return "known", reason
    if all(threw):
        return ("wording" if want[1] == got[1] or "!!" in (want[0], got[0]) else "refused"), ""
    return ("refused" if any(threw) else "values"), ""


def main():
    args = sys.argv[3:]
    number = lambda name, default: int(args[args.index(name) + 1]) if name in args else default
    reference, candidate = (os.path.abspath(p) for p in sys.argv[1:3])
    count, seed, jobs = number("--count", 4000), number("--seed", 1), number("--jobs", 6)
    batches, rng = [], random.Random(seed)
    for sizes, batch, share in TIERS:
        maker, left = Maker(rng, sizes), round(count * share)
        while left > 0:
            batches.append([(maker.expression if '--regex' in args else maker.program)() for _ in range(min(batch, left))])
            left -= batch
    tally, seen = Counter(), []
    with tempfile.TemporaryDirectory() as root, ThreadPoolExecutor(jobs) as pool:
        subprocess.run([reference, "--root", root, "open"], check=True, capture_output=True)
        both = pool.map(lambda b: (b, run(reference, root, b), run(candidate, root, b)), batches)
        for programs, wants, gots in both:
            for program, want, got in zip(programs, wants, gots):
                kind, reason = judge(program, want, got)
                seen.append((kind, reason, program, want, got))
        asked = [d for d in seen if d[0] in ("values", "refused")] if shutil.which("node") else []
        right = {d[2]: n for d, n in zip(asked, run("node", root, [d[2] for d in asked]))} if asked else {}
    for kind, reason, program, want, got in seen:
        node = right.get(program)
        # Error texts are each engine's own, so for a refusal only its type counts.
        same = lambda side: node and (node[:2] == side[:2] if isinstance(node, list) and isinstance(side, list) and node[:1] == side[:1] == ["!"] else json.dumps(node) == json.dumps(side))
        if kind in ("values", "refused") and same(got): kind, reason = "known", "Node.js answers as this build does"
        tally[kind + (": " + reason if reason else "")] += 1
        if kind in ("values", "refused", "broken") or "--all" in args and kind != "same":
            print(f"{kind.upper()} {program}\n  want {json.dumps(want)[:300]}\n  got  {json.dumps(got)[:300]}" + (f"\n  node {'agrees with the reference' if same(want) else json.dumps(node)[:300]}" if node else ""))
    print(json.dumps({"programs": sum(tally.values()), "seed": seed, **dict(sorted(tally.items()))}))
    return 1 if tally["values"] or tally["refused"] or tally["broken"] else 0


sys.exit(main())
