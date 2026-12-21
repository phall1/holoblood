import {createRuntime} from "./runtime.js";
import {diagram,compare} from "./diagram.js";

const el=id=>document.getElementById(id);
const canvas=el("drawing"), ctx=canvas.getContext("2d");
const reduced=matchMedia("(prefers-reduced-motion: reduce)");
const inputs={speed:.012};
let before,after,wires,network,changes,edit;
let frames,lastTrace,ran;
let selected="lobes", layer="both", paused=reduced.matches, visible=false, request=0;

function snapshot(engine) {
  return {engine,program:engine.exportProgram(),info:engine.inspect()};
}

function patch(branch,values) {
  const expect={},nodes={};
  for (const [id,value] of Object.entries(values)) {
    expect[id]=branch.info.definitions[id];
    nodes[id]={op:"const",value};
  }
  const update={expect,nodes};
  // Warm this exact state so the second frame isolates the cost of the edit.
  branch.engine.frame(0,inputs);
  const receipt=branch.engine.patch(update);
  const frame=branch.engine.frame(0,inputs);
  Object.assign(branch,snapshot(branch.engine));
  return {receipt,update,frame};
}

function parameters(branch) {
  const {lobes,base}=branch.program.nodes;
  return {lobes:lobes.value,base:base.value};
}

function describe(branch) {
  const {lobes,base}=parameters(branch);
  return `${lobes} petals · ${base.toFixed(2)}`;
}

function inspect(id) {
  selected=id;
  network(after.program,changes,id);
  const node=after.program.nodes[id];
  const args=node.args?.join(", ") ?? node.name ?? node.value ?? "";
  el("expression").textContent=`${id} = ${node.op}(${args})`;
  const address=b=>b.info.definitions[id];
  el("addresses").textContent=[before,after].map(b=>address(b).slice(0,9)).join(" → ");
  el("addresses").title=[before,after].map(address).join("\n");
  el("definition-status").textContent=changes[id];
  const order=after.info.order;
  el("plan-position").textContent=`${id} · ${order.indexOf(id)+1} of ${order.length}`;
  el("read-set").textContent=node.args ? `Reads ${node.args.join(", ")}` : `Source: ${node.op}`;
  showCache();
  for (const button of el("plan").children) button.setAttribute("aria-pressed",button.textContent===id);
}

function showCache() {
  el("cache-result").textContent=`${selected} · ${ran.includes(selected) ? "evaluated" : "cache hit"}`;
}

function plan() {
  const {inputs:bindings}=after.info;
  el("host-input").textContent=bindings.map(name=>`${name} = ${inputs[name]}`).join(", ");
  const [slot,value]=Object.entries(after.program.next)[0];
  el("state-write").textContent=`${value} → ${slot} (next)`;
  for (const id of after.info.order) {
    const button=document.createElement("button");
    button.textContent=id;
    button.onclick=()=>inspect(id);
    el("plan").append(button);
  }
}

function trace({evaluated,recomputed,order}) {
  const key=recomputed.join(" ");
  if (key===lastTrace) return;
  lastTrace=key;
  ran=recomputed;
  showCache();
  el("trace-count").textContent=`${evaluated} ran · ${order.length-evaluated} cached`;
  for (const button of el("plan").children) {
    const ran=recomputed.includes(button.textContent);
    button.dataset.ran=ran;
    button.setAttribute("aria-label",`${button.textContent}: ${ran ? "evaluated" : "cached"}`);
  }
}

function source() {
  const name=el("which-source").value;
  const data={after:after.program,before:before.program,edit,diagram:wires.exportProgram()}[name];
  el("portrait-code").textContent=JSON.stringify(data,null,2);
}

function save() {
  const name=el("which-source").value;
  const data=name==="edit" ? JSON.stringify(edit) : {before,after,diagram:{engine:wires}}[name].engine.exportText();
  const link=document.createElement("a");
  link.download=name==="edit" ? "patch.json" : `${name}.holo`;
  link.href=URL.createObjectURL(new Blob([data],{type:"application/json"}));
  link.click();
  setTimeout(()=>URL.revokeObjectURL(link.href),1000);
}

function sync() {
  changes=compare(before,after);
  const statuses=Object.values(changes);
  const changed=statuses.filter(v=>v!=="unchanged").length;
  el("diff-summary").textContent=`${changed} changed · ${statuses.length-changed} unchanged`;
  el("revision").textContent=`.holo v${after.program.version} · revision ${after.info.revision}`;
  el("binding").textContent=`x, y → ${frames[1].x.length.toLocaleString("en-US")} points`;
  el("pin").disabled=el("undo-portrait").disabled=!changed;
  el("before-label").textContent=`Before · ${describe(before)}`;
  el("after-label").textContent=`After · ${describe(after)}`;
  const {lobes,base}=parameters(after);
  el("petal-count").textContent=el("petals").value=lobes;
  el("core-radius").value=Math.round(base*100);
  el("radius-count").textContent=base.toFixed(2);
  inspect(selected);
  if (el("live-source").open) source();
  redraw();
}

function change(values) {
  const {receipt,update,frame}=patch(after,values);
  frames=[before.engine.frame(0,inputs),frame];
  trace(after.info);
  edit=update;
  el("recomputed").textContent=`${after.info.evaluated} evaluated · ${receipt.reused} reused`;
  selected=Object.keys(values)[0];
  if (layer==="before") display("both");
  sync();
}

function draw({x,y},color,weight) {
  ctx.beginPath();
  ctx.moveTo(x[0],y[0]);
  for (let i=1;i<x.length;i++) ctx.lineTo(x[i],y[i]);
  ctx.strokeStyle=color;
  ctx.lineWidth=weight;
  ctx.stroke();
}

const signals=el("signals").getContext("2d");
function plot({x,y}) {
  const {width,height}=signals.canvas;
  const turns=after.program.nodes.sweep.value/(2*Math.PI);
  const count=Math.round((x.length-1)/turns);
  signals.clearRect(0,0,width,height);
  for (const values of [x,y]) {
    signals.beginPath();
    for (let i=0;i<=count;i++) signals.lineTo(i*width/count,height*(.5-values[i]/7));
    signals.strokeStyle=values===x ? "#d8e7e6" : "#ffb46a";
    signals.lineWidth=2.5;
    signals.stroke();
  }
}

function redraw() {
  const [a,b]=frames;
  plot(b);
  const {width,height}=canvas;
  const radius=Math.max(parameters(before).base,parameters(after).base)+1;
  const scale=.485*Math.min(width,height)/radius;
  ctx.resetTransform();
  ctx.clearRect(0,0,width,height);
  ctx.setTransform(scale,0,0,-scale,width/2,height/2);
  const weight=Math.min(devicePixelRatio,2)/scale;
  if (layer!=="after") draw(a,layer==="both" ? "#8a9c9e66" : "#8a9c9ecc",weight*.83);
  if (layer!=="before") draw(b,"#ffae66d9",weight*.9);
  el("rotation").textContent=`${b.phase[0].toFixed(3)} rad`;
}

function render(advance) {
  frames=[before,after].map(({engine})=>{
    if (advance) engine.step(0,inputs);
    return engine.frame(0,inputs);
  });
  trace(after.engine.inspect());
  redraw();
}

function animate() {
  if (request || paused || !visible) return;
  request=requestAnimationFrame(()=>{
    request=0;
    if (paused || !visible) return;
    render(true);
    animate();
  });
}

function playback(stop) {
  paused=stop;
  el("freeze").textContent=paused ? "Play" : "Pause";
  animate();
}

function display(name) {
  layer=name;
  for (const button of el("compare").children) {
    button.setAttribute("aria-pressed",button.dataset.layer===name);
  }
  canvas.parentElement.dataset.layer=name;
}

function controls() {
  el("petals").oninput=e=>change({lobes:e.target.valueAsNumber});
  el("core-radius").oninput=e=>change({base:e.target.valueAsNumber/100});
  el("pin").onclick=()=>{frames[0]=patch(before,parameters(after)).frame;sync();};
  el("undo-portrait").onclick=()=>change(parameters(before));
  el("freeze").onclick=()=>playback(!paused);
  el("single-step").onclick=()=>{playback(true);render(true);};
  el("repeat").onclick=()=>{playback(true);render(false);};
  reduced.onchange=()=>{if (reduced.matches) playback(true);};
  for (const button of el("compare").children) {
    button.onclick=()=>{display(button.dataset.layer);redraw();};
  }
  el("live-source").ontoggle=()=>{if (el("live-source").open) source();};
  el("which-source").onchange=source;
  el("save-portrait").onclick=save;
  el("experiment").disabled=false;
  playback(paused);
  new ResizeObserver(()=>{
    const ratio=Math.min(devicePixelRatio,2);
    canvas.width=Math.round(canvas.clientWidth*ratio);
    canvas.height=Math.round(canvas.clientHeight*ratio);
    redraw();
  }).observe(canvas);
  new IntersectionObserver(([entry])=>{
    visible=entry.isIntersecting;
    animate();
  }).observe(canvas);
}

async function start() {
  const [a,b,layout,program]=await Promise.all([
    createRuntime(),createRuntime(),createRuntime(),fetch("/portrait.holo").then(r=>r.text())
  ]);
  a.load(program);
  b.load(program);
  before=snapshot(a);
  after=snapshot(b);
  wires=layout;
  network=diagram(el("network"),after.program,wires,inspect);
  plan();
  change({lobes:7});
  controls();
}

start().catch(error=>{
  el("diff-summary").textContent="Engine unavailable. Reload to retry.";
  console.error(error);
});
