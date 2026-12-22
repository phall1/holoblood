const $ = id => document.getElementById(id);
const data = JSON.parse($("bundle").textContent);
const {report, images} = data;
const {width:w, height:h, change, registration:fit, sources} = report;
const canvas = document.querySelector("canvas"), ctx = canvas.getContext("2d");
const divider = $("divider"), dates = [...$("dates").children];
const percent = n => `${(100*n).toFixed(2)}%`;
const label = key => data[key] || sources[key].name;
function element(tag,text) {
  const el = document.createElement(tag);
  el.textContent = text;
  return el;
}
document.title = $("title").textContent = data.title;
$("credit").textContent = data.credit || "";
$("percent").textContent = percent(change.strong_fraction);
for (const key of ["strong","uncertain"]) {
  $(key).style.width = `${100*change[key+"_fraction"]}%`;
  $(key+"Count").textContent = change[key+"_pixels"].toLocaleString();
}
for (const [key,value] of [
  ["Overlap",percent(fit.overlap_fraction)],["Inliers",`${fit.inliers} / ${fit.matches}`],
  ["Median error",`${fit.median_error_px.toFixed(2)} px`],["Frame",`${w} × ${h}`]
]) {
  const row = element("div","");
  row.className="row";
  row.append(element("dt",key),element("dd",value));
  $("quality").append(row);
}
for (const key of ["before","after"]) {
  $("sources").append(element("p",label(key)),element("code",sources[key].sha256));
}
await Promise.all(Object.keys(images).map(async key=>{
  const img = new Image();
  img.src = "data:image/png;base64,"+images[key];
  await img.decode();
  images[key] = img;
}));
const sample = document.createElement("canvas");
sample.width=sample.height=1;
const reader=sample.getContext("2d",{willReadFrequently:true});
const clamp=(v,min,max)=>Math.max(min,Math.min(v,max));
let mode="split", split=.5, zoom=1, x=0, y=0, point=null, drag=null;
const notes=[];
function frame() {
  const {width,height}=canvas.getBoundingClientRect();
  const k=Math.min(width/w,height/h)*zoom;
  const dx=Math.max(0,(w*k-width)/2), dy=Math.max(0,(h*k-height)/2);
  x=clamp(x,-dx,dx); y=clamp(y,-dy,dy);
  return {width,height,k,left:(width-w*k)/2+x,top:(height-h*k)/2+y};
}
function draw() {
  const {width,height,k,left,top}=frame();
  const ratio=Math.min(2,window.devicePixelRatio);
  if(!width||!height)return;
  canvas.width=Math.round(width*ratio);canvas.height=Math.round(height*ratio);
  ctx.scale(ratio,ratio);
  ctx.imageSmoothingEnabled=k<3;
  const image = key=>ctx.drawImage(images[key],left,top,w*k,h*k);
  if (mode==="split") {
    image("before");
    ctx.save();
    ctx.beginPath();ctx.rect(width*split,0,width,height);ctx.clip();
    image("after");ctx.restore();
  } else image(mode);
  notes.forEach((note,i)=>mark(note,String(i+1)));
  if(point)mark(point,"+");
  function mark(p,name) {
    const px=left+(p.x+.5)*k,py=top+(p.y+.5)*k;
    ctx.fillStyle="#ff9955";ctx.strokeStyle="#222";ctx.lineWidth=1.5;
    ctx.beginPath();ctx.arc(px,py,10,0,2*Math.PI);ctx.fill();ctx.stroke();
    ctx.fillStyle="#171818";ctx.font="bold 12px system-ui";ctx.textAlign="center";
    ctx.fillText(name,px,py+4);
  }
  divider.hidden=mode!=="split";
  divider.style.left=`${split*100}%`;
  divider.setAttribute("aria-valuenow",Math.round(split*100));
  $("scale").textContent=Math.round(zoom*100)+"%";
  dates[0].textContent=mode==="split"?label("before"):({change:"Difference classes",residual:"Residual intensity"}[mode]||label(mode));
  dates[1].hidden=mode!=="split";
  dates[1].textContent=label("after");
}
new ResizeObserver(draw).observe($("stage"));
for (const button of document.querySelectorAll("[data-mode]")) {
  button.onclick=()=>{
    mode=button.dataset.mode;
    for(const b of document.querySelectorAll("[data-mode]"))b.setAttribute("aria-pressed",b===button);
    draw();
  };
}
function magnify(factor,px=0,py=0) {
  const next=clamp(zoom*factor,1,16);
  x=px+(x-px)*next/zoom; y=py+(y-py)*next/zoom;
  zoom=next;draw();
}
$("fit").onclick=()=>magnify(0);
$("less").onclick=()=>magnify(1/1.5);
$("more").onclick=()=>magnify(1.5);
canvas.onwheel=e=>{
  e.preventDefault();
  magnify(Math.exp(-e.deltaY*.002),e.offsetX-canvas.clientWidth/2,e.offsetY-canvas.clientHeight/2);
};
function slide(e) {
  const bounds=canvas.getBoundingClientRect();
  split=clamp((e.clientX-bounds.left)/bounds.width,.04,.96);draw();
}
divider.onpointerdown=e=>{divider.setPointerCapture(e.pointerId);slide(e)};
divider.onpointermove=e=>{if(divider.hasPointerCapture(e.pointerId))slide(e)};
divider.onkeydown=e=>{
  if(!["ArrowLeft","ArrowRight"].includes(e.key))return;
  e.preventDefault();split=clamp(split+(e.key==="ArrowLeft"?-.04:.04),.04,.96);draw();
};
canvas.onkeydown=e=>{
  if(e.key==="+"||e.key==="=")return magnify(1.5);
  if(e.key==="-")return magnify(1/1.5);
  if(e.key==="Enter")return inspect(canvas.clientWidth/2,canvas.clientHeight/2);
  const step={ArrowRight:[-30,0],ArrowLeft:[30,0],ArrowDown:[0,-30],ArrowUp:[0,30]}[e.key];
  if(step){e.preventDefault();x+=step[0];y+=step[1];draw()}
};
function inspect(px,py){
  const {left,top,k}=frame();
  const u=Math.floor((px-left)/k),v=Math.floor((py-top)/k);
  if(u<0||v<0||u>=w||v>=h)return;
  reader.drawImage(images.classes,u,v,1,1,0,0,1,1);
  const value=reader.getImageData(0,0,1,1).data[0];
  const verdict=["Below threshold","Uncertain","Strong"][value]||"Outside overlap";
  point={x:u,y:v,verdict};
  $("coords").textContent=`${u}, ${v} px`;
  $("pixel").textContent=`${u}, ${v} · ${verdict}`;
  draw();
}
canvas.onpointerdown=e=>{
  canvas.setPointerCapture(e.pointerId);
  drag={id:e.pointerId,x,y,px:e.clientX,py:e.clientY};
};
canvas.onpointermove=e=>{
  if(drag?.id!==e.pointerId)return;
  x=drag.x+e.clientX-drag.px;y=drag.y+e.clientY-drag.py;draw();
};
canvas.onpointerup=e=>{
  if(drag?.id!==e.pointerId)return;
  if(Math.hypot(e.clientX-drag.px,e.clientY-drag.py)<4)inspect(e.offsetX,e.offsetY);
  drag=null;
};
canvas.onpointercancel=()=>{drag=null};
function list(){
  $("notes").replaceChildren(...notes.map((note,i)=>{
    const li=element("li",""),go=element("button",`${i+1}. ${note.text}`),remove=element("button","×");
    go.onclick=()=>{zoom=3;const {k}=frame();x=(w/2-note.x-.5)*k;y=(h/2-note.y-.5)*k;draw()};
    remove.setAttribute("aria-label",`Remove note ${i+1}`);
    remove.onclick=()=>{notes.splice(i,1);list();draw()};
    li.append(go,remove);return li;
  }));
}
document.querySelector("form").onsubmit=e=>{
  e.preventDefault();
  const field=document.querySelector("textarea"),text=field.value.trim();
  if(!point || !text){$("hint").textContent="Select a point and enter a note.";return}
  if(notes.length>=60){$("hint").textContent="60 notes per export.";return}
  notes.push({...point,text,at:Math.floor(Date.now()/1000)});
  field.value="";point=null;$("coords").textContent="No point selected";
  $("hint").textContent="Export to save your notes.";
  list();draw();
};
function download(file,obj){
  const url=URL.createObjectURL(new Blob([JSON.stringify(obj,null,2)],{type:"application/json"}));
  const link=document.createElement("a");link.download=file;link.href=url;link.click();
  setTimeout(()=>URL.revokeObjectURL(url),1000);
}
$("report").onclick=()=>download("comparison.json",{...report,credit:data.credit,notes});
$("export").onclick=()=>{
  const at=Math.floor(Date.now()/1000);
  const add=fields=>({op:"case",input:{action:"add",case:"comparison",at,...fields}});
  const steps=["before","after"].map(key=>add({
    kind:"source",id:`image:${key}`,text:`${key}: ${label(key)}`.slice(0,512),
    source:(data.credit||"Local image").slice(0,400),reference:"sha256:"+sources[key].sha256
  }));
  const cites=["image:before","image:after"];
  steps.push(add({kind:"annotation",id:"comparison:alignment",source:"HoloRune image registration",cites,
    text:`${fit.inliers}/${fit.matches} inliers; median residual ${fit.median_error_px.toFixed(2)} px. ${percent(change.strong_fraction)} strong visual difference in overlap.`}));
  notes.forEach((n,i)=>steps.push(add({kind:"annotation",id:`note:${i+1}`,source:"Local reviewer",at:n.at,cites,
    text:`Before pixel (${n.x}, ${n.y}), ${n.verdict}: ${n.text}`})));
  steps.push({op:"layout",input:{steps:48,planar:true}});
  download("comparison.plan.json",{create:true,steps});
};
draw();
