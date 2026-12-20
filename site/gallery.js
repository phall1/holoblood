const get = id => document.getElementById(id);
const capture = get("capture"), reveal = get("reveal"), listing = get("listing");
const copy = get("copy-source"), source = get("script-source");
const scripts = {room:"room", atlas:"room", graph:"graph", field:"field", helix:"assembly"};
const commands = {
  room:"holo demo --nodes 1000000000\nholo show",
  atlas:"holo demo --nodes 1000000000\nholo render atlas.png --clean",
  graph:"holo demo\nholo script demo/graph.js\nholo render graph.png --clean",
  field:"holo demo\nholo script demo/field.js\nholo render field.png --clean",
  helix:"holo open\nholo script demo/assembly.js\nholo timeline --time 6\nholo render helix.png --clean"
};
let scene = "room", pinned = false, sources;

function display(open) {
  listing.hidden = !open;
  reveal.setAttribute("aria-expanded",open);
  reveal.textContent = pinned ? "Close ×" : open ? "Pin code" : "Code </>";
}

function update() {
  const name = scripts[scene];
  get("script-name").textContent = `demo/${name}.js`;
  copy.disabled = !sources;
  copy.textContent = "Copy JS";
  source.textContent = sources ? `// Fresh session · reproduction commands\n// ${commands[scene].replaceAll("\n","\n// ")}\n\n${sources[name]}` : "Loading…";
  source.parentElement.scrollTo(0,0);
}

capture.addEventListener("scene",e=>{scene=e.detail; update();});
capture.onpointerenter = e=>{if (e.pointerType==="mouse") display(true);};
capture.onpointerleave = ()=>{if (!pinned && !listing.matches(":focus-within")) display(false);};
reveal.onclick = ()=>{pinned=!pinned; display(pinned);};
document.addEventListener("keydown",e=>{
  if (e.key!=="Escape" || listing.hidden) return;
  if (listing.matches(":focus-within")) reveal.focus();
  pinned=false;
  display(false);
});
copy.onclick = async ()=>{
  try {
    await navigator.clipboard.writeText(sources[scripts[scene]]);
    copy.textContent = "Copied";
  } catch { copy.textContent = "Select manually"; }
};
update();
fetch("/gallery.json").then(r=>r.json()).then(data=>{sources=data; update();})
  .catch(()=>{source.textContent="Source unavailable. Reload to retry.";});
