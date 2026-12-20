import {createRuntime} from "./runtime.js";
import {DAY, flightFeed, schedule, timeline} from "./flights.js";

const el = id => document.getElementById(id);
const canvas = el("traffic");
const ctx = canvas.getContext("2d");
const paper = document.createElement("canvas");
const flights = schedule();
let clock;
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const radians = Math.PI/180;
const plane = new Path2D("M6 0 Q6 -1 1 -1 L-1 -5 -2 -5 -1 -1 -4 -.6 -5 -2 -6 -2 -5 0 -6 2 -5 2 -4 .6 -1 1 -2 5 -1 5 1 1 Q6 1 6 0");
const ink = "#29281f", red = "#b93310";
let width, height, land, selected, hits = [], feed, visible = false, pending = false;
let earth, sphere=false, sampled, frame;
let showFlights=true;

const x = lon => (lon+180)*width/360;
const y = lat => (90-lat)*height/150;
const project = (lon,lat)=>sphere ? earth.project(lon,lat) : [x(lon),y(lat)];
const utc = seconds => new Date(Math.floor(seconds)*1000).toISOString().slice(11,19);
const hhmm = seconds => utc(seconds).slice(0,5);

function background() {
  width = canvas.clientWidth;
  height = canvas.clientHeight;
  const scale = Math.min(devicePixelRatio,2);
  canvas.width = Math.round(width*scale);
  canvas.height = Math.round(height*scale);
  ctx.setTransform(scale,0,0,scale,0,0);
  if (sphere) return earth.update();
  if (paper.width===canvas.width && paper.height===canvas.height) return;
  paper.width=canvas.width;
  paper.height=canvas.height;
  drawPaper(scale);
}

function drawPaper(scale) {
  const g = paper.getContext("2d");
  g.scale(scale,scale);
  g.fillStyle = "#faf7ee";
  g.fillRect(0,0,width,height);
  g.fillStyle = "#ddd9c8";
  g.strokeStyle = "#bdb8a5";
  g.lineWidth = .65;
  for (const polygon of land) {
    g.beginPath();
    for (const ring of polygon) {
      ring.forEach(([lon,lat],i) => i ? g.lineTo(x(lon),y(lat)) : g.moveTo(x(lon),y(lat)));
      g.closePath();
    }
    g.fill("evenodd");
    g.stroke();
  }
  g.strokeStyle = "#6b675530";
  g.lineWidth = .7;
  g.beginPath();
  for (let lon=-150;lon<=150;lon+=30) {g.moveTo(x(lon),0);g.lineTo(x(lon),height);}
  for (let lat=-30;lat<=60;lat+=30) {g.moveTo(0,y(lat));g.lineTo(width,y(lat));}
  g.stroke();
  g.font = "italic 13px Georgia";
  g.textAlign = "center";
  g.fillStyle = "#827e6c";
  for (const [label,lon,lat] of [["Pacific Ocean",-139,-11],["Atlantic Ocean",-24,9],["Indian Ocean",78,-17]]) {
    g.fillText(label,x(lon),y(lat));
  }
  const routes = new Set();
  for (const f of flights) {
    const key = [f.a.code,f.b.code].sort().join();
    if (routes.has(key)) continue;
    routes.add(key);
    route(g,f,0,1,"#64553743",.7);
  }
}

function position(f,t) {
  const a = Math.sin(f.angle*(1-t)), b = Math.sin(f.angle*t);
  const [i,j,k] = f.a.xyz.map((v,n)=>v*a+f.b.xyz[n]*b);
  return project(Math.atan2(j,i)/radians,Math.atan2(k,Math.hypot(i,j))/radians);
}

function route(g,f,start,end,color,weight) {
  g.beginPath();
  const count = Math.max(2,Math.ceil((end-start)*100));
  let last,previousY;
  for (let n=0;n<=count;n++) {
    const point=position(f,start+(end-start)*n/count);
    if (!point) {last=undefined;continue;}
    const [px,py] = point;
    if (last === undefined) g.moveTo(px,py);
    else if (!sphere && Math.abs(last-px)>width/2) {
      const shift = last>px ? width : -width;
      g.lineTo(px+shift,py);
      g.moveTo(last-shift,previousY);
    }
    g.lineTo(px,py);
    last=px;
    previousY=py;
  }
  g.lineWidth=weight;
  g.strokeStyle=color;
  g.stroke();
}

function symbol(f,t,px,py,focus) {
  const [ahead,down]=position(f,t+.001) ?? [px+1,py];
  const dx=ahead-px;
  const angle=Math.atan2(down-py,sphere ? dx : dx-Math.round(dx/width)*width);
  ctx.save();
  ctx.translate(px,py);
  ctx.rotate(angle);
  const zoom=focus ? 1.65 : .88;
  ctx.scale(zoom,zoom);
  ctx.fillStyle=focus ? (sphere ? "#ffbf42" : red) : (sphere ? "#fff8e5" : ink);
  ctx.strokeStyle=sphere ? "#151512" : "#faf7ee";
  ctx.lineWidth=1.2;
  ctx.stroke(plane);
  ctx.fill(plane);
  ctx.restore();
}

function port({code,lon,lat}) {
  const point=project(lon,lat);
  if (!point) return;
  const [px,py]=point;
  if (px<0 || px>width || py<0 || py>height) return;
  ctx.fillStyle=ink;
  ctx.beginPath();
  ctx.arc(px,py,4,0,2*Math.PI);
  ctx.fill();
  const left=Math.min(width-38,Math.max(0,px-19));
  ctx.fillRect(left,py-31,38,21);
  ctx.textAlign="center";
  ctx.fillStyle="#fffdf4";
  ctx.font="bold 12px monospace";
  ctx.fillText(code,left+19,py-16);
}

function track(frame, time) {
  const f=flights[selected], t=frame.progress[selected];
  const active=frame.active[selected];
  if (!sphere || showFlights) drawTrack(f,t,active);
  text("itinerary",`${f.a.city} → ${f.b.city}`);
  text("journey",`${hhmm(f.departure)} → ${hhmm(f.departure+f.duration)}${f.departure+f.duration>=DAY ? " +1" : ""} UTC`);
  const until=(f.departure-time%DAY+DAY)%DAY;
  text("distance",active ? `${Math.round(f.km*(1-t)).toLocaleString("en-US")} km to go`
    : `On ground · departs in ${Math.floor(until/3600)}h ${Math.floor(until/60)%60}m`);
}

function drawTrack(f,t,active) {
  route(ctx,f,0,1,"#fffaf0",4);
  route(ctx,f,0,1,"#d38364",1.7);
  if (active) route(ctx,f,0,t,sphere ? "#ffb122" : red,2.5);
  port(f.a);
  port(f.b);
  const point=project(frame.lon[selected],frame.lat[selected]);
  if (active && point) symbol(f,t,...point,true);
}

function paint(time) {
  frame=feed.sample(time);
  sampled=time;
  if (sphere) ctx.clearRect(0,0,width,height);
  else ctx.drawImage(paper,0,0,width,height);
  hits=[];
  let count=0;
  const hidden=sphere && !showFlights;
  frame.active.forEach((active,i)=>{
    if (!active) return;
    count++;
    if (hidden) return;
    const point=project(frame.lon[i],frame.lat[i]);
    if (!point) return;
    const [px,py]=point;
    if (px<0 || px>width || py<0 || py>height) return;
    hits.push({px,py,i});
    if (i!==selected) symbol(flights[i],frame.progress[i],px,py,false);
  });
  if (selected===undefined) {
    const best=hits.filter(({i})=>flights[i].a.code==="JFK" && flights[i].b.code==="LHR");
    selected=(best[0] || hits.find(({i,px})=>px>width*.32 && px<width*.68 && flights[i].km>6800) || hits[0]).i;
    el("flight").value=selected;
  }
  text("airborne",count);
  track(frame,time);
}

function text(id,value) {
  const item=el(id);
  if (item.textContent!==String(value)) item.textContent=value;
}

let lastMode;
function controls({time,start,edge,live,playing}) {
  const date=new Date(time*1000).toUTCString().slice(5,11);
  text("utc",`${date} · ${utc(time)} UTC`);
  el("seek").max=Math.ceil(edge-start);
  el("seek").value=Math.floor(time-start);
  el("seek").setAttribute("aria-valuetext",el("utc").textContent);
  text("first",hhmm(start));
  text("last",hhmm(edge));
  const mode=live ? "Simulated live" : playing ? "Replay" : "Paused";
  if (lastMode===mode) return;
  lastMode=mode;
  el("live").setAttribute("aria-pressed",live);
  el("live").textContent=live ? "Live · 1×" : "Go live";
  el("mode").textContent=mode;
  el("pace").disabled=live;
  el("playback").textContent=playing ? "Ⅱ" : "▶";
  el("playback").setAttribute("aria-label",playing ? "Pause flights" : "Resume flights");
}

let lastPaint=-Infinity;
function refresh(now=performance.now()) {
  const state=clock.read();
  controls(state);
  paint(state.time);
  lastPaint=now;
  if (!state.playing || !visible || pending) return;
  pending=true;
  if (state.live) setTimeout(()=>requestAnimationFrame(tick),250);
  else requestAnimationFrame(tick);
}

function tick(now) {
  pending=false;
  if (!visible) return;
  const state=clock.read();
  if (!state.playing) return;
  if (now-lastPaint >= (state.live ? 250 : 1000/60-1)) refresh(now);
  else {pending=true;requestAnimationFrame(tick);}
}

function choose(i) {
  selected=i;
  el("flight").value=i;
  if (sphere) locate();
  else panToSelection();
  refresh();
}

function panToSelection() {
  const lon=frame.active[selected] ? frame.lon[selected] : flights[selected].a.lon;
  const window=canvas.parentElement;
  window.scrollLeft=x(lon)-window.clientWidth/2;
}

function locate() {
  const f=flights[selected];
  if (frame.active[selected]) earth.center(frame.lon[selected],frame.lat[selected]);
  else earth.center(f.a.lon,f.a.lat);
}

function view(on) {
  sphere=on;
  el("earth").hidden=el("zoom").hidden=!on;
  canvas.parentElement.classList.toggle("sphere",on);
  el("flat").setAttribute("aria-pressed",!on);
  el("globe").setAttribute("aria-pressed",on);
  el("tip").textContent=on ? "Drag or use arrows to rotate · Pinch or scroll to zoom." : "Select Earth for satellite imagery.";
  if (on) locate();
  else earth?.stop();
  // Equal-sized views don't trigger ResizeObserver, even after a globe resize.
  if (canvas.clientWidth===width && canvas.clientHeight===height) resize();
}

function resize() {
  background();
  refresh();
  if (!sphere) panToSelection();
}

function earthControls() {
  el("globe").onclick=async ()=>{
    el("globe").disabled=true;
    try {
      const {createEarth}=await import("./earth.js");
      earth??=await createEarth(el("earth"),canvas,()=>paint(sampled));
      view(true);
      el("globe").disabled=false;
    } catch (error) {
      view(false);
      el("tip").textContent="Earth unavailable. Requires WebGL2 and the base image.";
      console.warn(error);
    }
  };
  el("earth").onwebglcontextlost=()=>{view(false);el("globe").disabled=true;};
  el("flat").onclick=()=>view(false);
  el("center").onclick=()=>{locate();refresh();};
  el("overlay").onclick=()=>{
    showFlights=!showFlights;
    el("overlay").setAttribute("aria-pressed",showFlights);
    text("overlay",showFlights ? "Hide flights" : "Show flights");
    paint(sampled);
  };
  el("in").onclick=()=>earth.zoom(1.6);
  el("out").onclick=()=>earth.zoom(1/1.6);
}

function connect() {
  earthControls();
  el("flight").replaceChildren(...flights.map((f,i)=>new Option(`${f.id} · ${f.a.code}–${f.b.code}`,i)));
  el("flight").onchange=e=>choose(Number(e.target.value));
  canvas.onclick=e=>{
    if (!hits.length || (sphere && earth.dragged())) return;
    const rect=canvas.getBoundingClientRect();
    const distance=({px,py})=>Math.hypot(px+rect.left-e.clientX,py+rect.top-e.clientY);
    const nearest=hits.reduce((a,b)=>distance(a)<distance(b)?a:b);
    if (distance(nearest)<20) {
      selected=nearest.i;
      el("flight").value=selected;
      refresh();
    }
  };
  el("restart").onclick=()=>{clock.replay();refresh();};
  el("playback").onclick=()=>{clock.toggle();refresh();};
  el("live").onclick=()=>{clock.follow();refresh();};
  el("pace").onchange=e=>{clock.rate(Number(e.target.value));refresh();};
  el("seek").oninput=e=>{clock.seek(clock.read().start+e.target.valueAsNumber);refresh();};
  el("flight-export").disabled=false;
  el("flight-export").onclick=()=>{
    const link=document.createElement("a");
    link.href=URL.createObjectURL(new Blob([feed.exportText()],{type:"application/json"}));
    link.download="flights.holo";
    link.click();
    setTimeout(()=>URL.revokeObjectURL(link.href),1000);
  };
}

async function start() {
  const [engine,polygons]=await Promise.all([createRuntime(),fetch("/land.json").then(r=>r.json())]);
  land=polygons;
  feed=flightFeed(engine,flights);
  clock=timeline(() => Date.now()/1000);
  if (reduced.matches) clock.toggle();
  new ResizeObserver(()=>{
    resize();
    if (!el("flight").options.length) {
      connect();
      el("flight").value=selected;
    }
  }).observe(canvas);
  new IntersectionObserver(([entry])=>{
    visible=entry.isIntersecting;
    if (visible && width) refresh();
  }).observe(el("flights"));
  reduced.onchange=()=>{if (reduced.matches && clock.read().playing) {clock.toggle();refresh();}};
}

// Start the replay when the visitor reaches this example.
new IntersectionObserver(([entry],observer)=>{
  if (!entry.isIntersecting) return;
  observer.disconnect();
  start().catch(error=>{el("utc").textContent="Flight data unavailable";console.error(error);});
}).observe(el("flights"));
