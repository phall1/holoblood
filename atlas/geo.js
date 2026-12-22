const degrees = 180 / Math.PI;
function project([x, y, z]) {
  if (![x,y,z].every(Number.isFinite) || !Math.hypot(x,y,z)) return null;
  return [Math.atan2(x,z) * degrees, Math.atan2(y,Math.hypot(x,z)) * degrees];
}

function fixes(entity) {
  const {kind, data, position = [0,0,0]} = entity;
  const geometry = data.geometry;
  if (kind === 'node' && geometry?.type === 'Point') {
    const [x,y] = geometry.coordinates ?? [];
    if (![x,y].every(Number.isFinite) || Math.abs(x)>180 || Math.abs(y)>90) return [];
    return [{point:[x,y]}];
  }
  if (data.geo !== true) return [];
  if (kind !== 'track') return [{point:project(position)}];
  const breaks = new Set(data.breaks);
  return (data.samples ?? []).map(([time,x,y,z],i) => ({
    time, gap:breaks.has(i),
    point:project([x+position[0],y+position[1],z+position[2]]),
  }));
}

export function records(world) {
  const result = [];
  for (const [id, entity] of Object.entries(world.entities)) {
    const d = entity.data;
    if (entity.hidden || !d || d.graph_only || d.missing || d.properties?.missing) continue;
    const samples = fixes(entity);
    if (!samples.some(s => s.point)) continue;
    const label = entity.label || id;
    const group = d.kind || entity.kind;
    const search = [label,id,group,d.mmsi,d.imo,d.country].join(' ').toLowerCase();
    result.push({id,label,group,search,entity,samples});
  }
  return result;
}

export function current(samples, at) {
  let lo = 0, hi = samples.length;
  while (lo < hi) {
    const i = Math.floor((lo+hi)/2);
    if (samples[i].time > at) hi = i;
    else lo = i+1;
  }
  return samples[lo-1];
}

export function trails(samples, at) {
  const paths = [];
  let line = [];
  for (const {point,time,gap} of samples) {
    if (time > at) break;
    if (gap || !point || Math.abs(point[0] - line.at(-1)?.[0]) > 180) line = [];
    if (!point) continue;
    line.push(point);
    if (line.length === 2) paths.push(line);
  }
  return paths;
}

export function clock(t) {
  if (!Number.isFinite(t)) return '—';
  if (t < 1e9 || t > 1e10) return `${+t.toFixed(4)} s`;
  return new Date(t*1000).toISOString().replace('T',' ').slice(0,19) + ' UTC';
}
