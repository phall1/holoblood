// Run after sh web/build.sh and a native release build.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { initSync } from "../site/holorune.js";
import { createRuntime } from "../site/runtime.js";
import { compare,dependencies,wiring } from "../site/diagram.js";

initSync({module: readFileSync(new URL("../site/holorune_bg.wasm",import.meta.url))});
const binary = process.env.HOLO || "./target/release/holo";
let runtime;
for (const name of ["orbit","bloom","resonance","portrait","feedback"]) {
  // Each native invocation starts cold. A warm runtime reuses shared addresses.
  runtime?.dispose();
  runtime=await createRuntime();
  const path = `demo/${name}.holo`;
  const source = readFileSync(path,"utf8");
  const inputs = ["portrait","feedback"].includes(name) ? {speed: .25} : {};
  const native = JSON.parse(execFileSync(binary,["eval",path,"--inspect","--time","1","--inputs",JSON.stringify(inputs)]));
  runtime.load(source);
  const output = runtime.frame(1,inputs);
  assert.deepEqual(runtime.inspect().definitions,native.inspect.definitions);
  assert.deepEqual(runtime.inspect().order,native.inspect.order);
  assert.deepEqual(runtime.inspect().recomputed,native.inspect.recomputed);
  for (const [id, values] of Object.entries(output)) {
    const expected = native.outputs[id];
    assert.equal(values.length,expected.len);
    assert.ok(Math.abs(Math.min(...values)-expected.min)<1e-9,id);
    assert.ok(Math.abs(Math.max(...values)-expected.max)<1e-9,id);
  }
  console.log(name, "native / Wasm addresses, lengths and ranges agree");
}
const state = runtime.inspect();
assert.throws(() => runtime.load([1,1,{a:{op:"u"}},{x:"a"},{}]));
assert.throws(() => runtime.patch({
  expect: {lobes: state.definitions.lobes}, nodes: {lobes:["const",[],3,null,null]}
}));
assert.deepEqual(runtime.inspect(), state);
runtime.step(0,{speed:.25});
const edit = {expect:{lobes:state.definitions.lobes},nodes:{lobes:{op:"const",value:7}}};
assert.ok(runtime.patch(edit).reused>0);
assert.throws(()=>runtime.patch(edit));
const checkpoint = runtime.checkpoint();
const fork = await createRuntime();
fork.load(checkpoint);
assert.equal(fork.inspect().state.angle,.25);
assert.deepEqual(runtime.frame(0,{speed:1}),fork.frame(0,{speed:1}));
const signed = {version:1,size:1,nodes:{a:{op:"const",value:-0},b:{op:"input",name:"n"}},outputs:{a:"a",b:"b"}};
fork.load(signed);
assert.equal(fork.frame(0,{n:-0}).a[0],-0);
assert.equal(fork.frame(0,{n:-0}).b[0],-0);
signed.nodes.a.value=0;
fork.load(signed);
assert.equal(fork.frame(0,{n:0}).a[0],0);
const source=readFileSync("site/portrait.holo","utf8");
assert.equal(source,readFileSync("demo/portrait.holo","utf8"));
runtime.load(source);
const inputs={speed:.012};
runtime.step(0,inputs);
const preview=runtime.frame(0,inputs);
const before={program:runtime.exportProgram(),info:runtime.inspect()};
runtime.patch({expect:{lobes:before.info.definitions.lobes},nodes:{lobes:{op:"const",value:7}}});
const changed=runtime.frame(0,inputs);
assert.deepEqual(changed.phase,preview.phase);
assert.notDeepEqual(changed.x,preview.x);
const after={program:runtime.exportProgram(),info:runtime.inspect()};
const diff=compare(before,after);
assert.equal(diff.lobes,"edited");
assert.equal(diff.radius,"downstream");
assert.equal(diff.phase,"unchanged");
assert.deepEqual(after.info.order.filter(id=>diff[id]!=="unchanged"),after.info.recomputed);
const edges=dependencies(after.program);
assert.deepEqual(edges.filter(edge=>edge.delay),[{from:"advance",to:"phase",delay:true}]);
fork.load(wiring(edges));
const {x,y}=fork.frame(0);
assert.equal(x.length,edges.length*33);
assert.equal(y.length,x.length);
assert.ok(x.every(v=>v>=0 && v<=480) && y.every(v=>v>=0 && v<=396));
console.log("Portrait visual diff, state continuity, execution trace and wiring agree");
runtime.dispose();
fork.dispose();
