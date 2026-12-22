import {records,current,trails,clock} from './geo.js';
import {feature,collection,style} from './style.js';

const $ = id => document.getElementById(id);
const dialog = document.querySelector('dialog');
const mobile = matchMedia('(max-width:800px)');
const json = async (url,options) => {
  const response = await fetch(url,options);
  if (!response.ok) throw Error(`HTTP ${response.status}`);
  return response.json();
};
const [world,cities] = await Promise.all([json('world'),json('places')]);
const places = collection(cities.map(([name,rank,x,y]) => feature([x,y],{name,rank})));
const all = records(world);
const byId = new Map(all.map(r => [r.id,r]));
const disabled = new Set();
let selected = byId.get(world.selected);
let at = world.time ?? 0;
let online = false, generation = 0, playing;
const colour = r => r.entity.color || '#8ddbcf';
const fix = r => current(r.samples,at);
const locationOf = r => r && fix(r)?.point;
const first = locationOf(selected) ?? all.find(locationOf)?.samples.at(0)?.point;

function notice(message) {
  $('notice').hidden = !message;
  $('notice').textContent = message;
}
if (mobile.matches) $('library').open = false;
if (!all.length) notice('No visible geographic entities in this world.');
export const map = new maplibregl.Map({
  container:'map',style:style(places,{}),center:first ?? [0,20],
  zoom:locationOf(selected) ? 6.3 : all.length === 1 ? 5 : 1.2,
  minZoom:0,maxZoom:20,attributionControl:false,renderWorldCopies:false,
});
map.addControl(new maplibregl.AttributionControl({compact:false}),'bottom-right');
map.addControl(new maplibregl.NavigationControl({visualizePitch:true}),'bottom-left');
map.addControl(new maplibregl.ScaleControl(),'bottom-left');
map.on('error',({error}) => {
  console.error(error);
  notice(online ? 'Map data unavailable. Choose Local only to disconnect.' : 'Map unavailable. Check WebGL and reload.');
});
map.on('style.load',draw);
const layers = ['points','fixed'];
map.on('click',layers,e => select(byId.get(e.features[0].properties.id)));
map.on('mouseenter',layers,() => map.getCanvas().style.cursor = 'pointer');
map.on('mouseleave',layers,() => map.getCanvas().style.cursor = '');
map.on('zoom',metric);
function metric() {
  $('metric').textContent = `${all.length.toLocaleString()} mapped  ·  z${map.getZoom().toFixed(1)}`;
}
metric();

function draw(refreshStatic = true) {
  const points = [], lines = [];
  const fixed = [];
  for (const r of all) {
    if (disabled.has(r.group)) continue;
    const isStatic = r.entity.kind !== 'track';
    if (isStatic && !refreshStatic) continue;
    const point = locationOf(r);
    if (!point) continue;
    const properties = {id:r.id,color:colour(r)};
    if (isStatic) fixed.push(feature(point,properties));
    else points.push(feature(point,properties));
    if (!$('trails').checked || r.samples.length < 2) continue;
    for (const line of trails(r.samples,at)) {
      lines.push(feature(line,properties,'LineString'));
    }
  }
  if (refreshStatic) map.getSource('fixed')?.setData(collection(fixed));
  map.getSource('points')?.setData(collection(points));
  map.getSource('tracks')?.setData(collection(lines));
  inspect();
  $('time').textContent = clock(at);
  $('scrub').value = at;
}

function fact(title,value) {
  if (value == null || value === '') return;
  const dt = document.createElement('dt'), dd = document.createElement('dd');
  dt.textContent = title;
  dd.textContent = value;
  $('facts').append(dt,dd);
}

function inspect() {
  const point = locationOf(selected);
  map.getSource('focus')?.setData(collection(point ? [feature(point,{name:selected.label})] : []));
  $('locate').disabled = !point;
  $('inspector').hidden = !selected;
  if (!selected) return;
  const {entity:e,label,id,group,samples} = selected;
  const d = e.data;
  $('kind').textContent = `${group}  /  ${e.status || 'unknown'}`;
  $('name').textContent = label;
  $('id').textContent = id;
  $('facts').replaceChildren();
  fact('Latitude  /  Longitude',point ? `${point[1].toFixed(5)}°  /  ${point[0].toFixed(5)}°` : 'No fix at this time');
  if (e.kind === 'track') {
    fact('Last fix',clock(fix(selected)?.time));
    fact('Total samples', samples.length);
  }
  fact('Type',d.type);
  fact('Country',d.country);
  fact('MMSI',d.mmsi);
  fact('Confidence',e.confidence);
  fact('Observed at · entity',clock(e.observed_at));
  const p = d.provenance;
  $('source').textContent = [p?.title,e.source,p?.license,p?.changes,p?.attribution,
    ...(e.links ?? []).map(id => `Linked: ${id}`)].filter(Boolean).join('\n\n') || 'Unknown source';
}

function locate() {
  const center = locationOf(selected);
  if (center) map.easeTo({center,zoom:Math.max(8,map.getZoom())});
}
function select(r) {
  selected = r;
  if (mobile.matches) $('library').open = false;
  inspect();
  locate();
}
$('close').onclick = () => select();
$('locate').onclick = locate;
$('globe').onclick = () => {
  const {clientHeight,clientWidth} = $('map');
  const zoom = Math.log2(Math.min(clientHeight,clientWidth)/340);
  map.easeTo({zoom:Math.max(0,zoom),pitch:0,bearing:0});
};

const groups = Map.groupBy(all,r => r.group);
for (const [name,items] of groups) {
  const box = document.createElement('input');
  box.type = 'checkbox';
  box.checked = true;
  const count = document.createElement('small');
  count.textContent = items.length.toLocaleString();
  const label = document.createElement('label');
  label.append(box,String(name),count);
  $('groups').append(label);
  box.onchange = () => {
    if (box.checked) disabled.delete(name);
    else disabled.add(name);
    if (disabled.has(selected?.group)) selected = undefined;
    draw();
    search();
  };
}
$('trails').onchange = draw;
function search() {
  const term = $('search').value.trim().toLowerCase();
  const list = $('results');
  list.replaceChildren();
  if (!term) return;
  for (const r of all) {
    if (!r.search.includes(term) || disabled.has(r.group)) continue;
    const button = document.createElement('button');
    button.textContent = `${r.label} · ${r.id}`;
    button.onclick = () => select(r);
    list.append(button);
    if (list.childElementCount === 20) break;
  }
  if (!list.childElementCount) list.textContent = 'No matching entities in active layers';
}
$('search').oninput = search;
$('search').onkeydown = e => {
  if (e.key === 'Enter') $('results').firstElementChild?.click();
};

let start = Infinity, end = -Infinity;
for (const {samples} of all) {
  if (samples[0].time == null) continue;
  start = Math.min(start,samples[0].time);
  end = Math.max(end,samples.at(-1).time);
}
if (end < start) start = end = at;
at = Math.min(end,Math.max(start,at));
Object.assign($('scrub'),{min:start,max:end,disabled:end === start});
$('play').disabled = $('latest').disabled = start === end;
function stop() {
  clearInterval(playing);
  playing = undefined;
  $('play').textContent = '▶';
  $('play').ariaLabel = 'Play timeline';
}
function seek(t) {
  stop();
  at = t;
  draw(false);
}
$('latest').onclick = () => seek(end);
$('scrub').oninput = e => seek(e.target.valueAsNumber);
$('play').onclick = () => {
  if (playing) return stop();
  if (at === end) at = start;
  $('play').textContent = 'Ⅱ';
  $('play').ariaLabel = 'Pause timeline';
  playing = setInterval(() => {
    at = Math.min(end,at+(end-start)/240);
    draw(false);
    if (at === end) stop();
  },100);
};

function local() {
  online = false;
  $('network').textContent = 'Local only';
  $('local').checked = true;
  $('terrain').checked = $('buildings').checked = false;
  update();
}
function consent() {
  dialog.returnValue = '';
  dialog.showModal();
}
dialog.onclose = () => {
  if (dialog.returnValue !== 'allow') return local();
  online = true;
  $('network').textContent = 'Disconnect';
  update();
};
$('network').onclick = () => {
  if (online) return local();
  $('streets').checked = true;
  consent();
};
for (const id of ['local','streets','imagery','terrain','buildings']) {
  $(id).onchange = () => {
    if (id === 'buildings' && $('buildings').checked) $('streets').checked = true;
    if (!$('streets').checked) $('buildings').checked = false;
    if (!online && id !== 'local') return consent();
    update();
  };
}

async function update() {
  const request = ++generation;
  notice('');
  const buildings = online && $('buildings').checked, terrain = online && $('terrain').checked;
  const imagery = online && $('imagery').checked;
  let tiles;
  if (online && $('streets').checked) {
    try {
      const data = await json('https://tiles.openfreemap.org/planet',{
        redirect:'error',credentials:'omit',signal:AbortSignal.timeout(10000),
      });
      if (request !== generation) return;
      tiles = data.tiles[0];
      if (!/^https:\/\/tiles\.openfreemap\.org\/planet\/[\w-]+\/\{z\}\/\{x\}\/\{y\}\.pbf$/.test(tiles)) throw Error();
    } catch {
      if (request !== generation) return;
      local();
      notice('Street tiles unavailable. Restored local geography.');
      return;
    }
  }
  map.setStyle(style(places,{tiles,terrain,imagery,buildings}),{diff:false});
  map.easeTo({pitch:buildings || terrain ? 54 : 0,...(buildings && {zoom:Math.max(map.getZoom(),15)})});
  $('hint').textContent = online ? 'Public tiles enabled. Disconnect to return to local geography.' :
    'Local coastlines and cities. Enable public tiles for more detail.';
}
