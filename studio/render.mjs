import { readFile, writeFile } from 'node:fs/promises';
import { basename, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { build } from 'esbuild';

const usage = 'node studio/render.mjs <world.json|model.glb> -o <new.html>';
const xyz = p => Array.isArray(p) && p.length === 3 && p.every(n => Number.isFinite(n) && Math.abs(n) <= 1e7);

function worldModel(bytes) {
  const { format, world } = JSON.parse(bytes);
  if (format !== 'holorune.world/1' || !world?.entities)
    throw Error('Expected holorune.world/1 from holo export');
  const meshes = [];
  for (const [id, e] of Object.entries(world.entities)) {
    const d = e.data ?? {};
    if (e.kind !== 'mesh' || e.hidden || d.graph_only === true || d.missing === true || d.properties?.missing === true) continue;
    const position = e.position ?? [0, 0, 0];
    const points = d.points;
    if (!xyz(position) || !Array.isArray(points) || !points.length || points.length % 3 || !points.every(xyz))
      throw Error(`Invalid triangle list or position: ${id}`);
    const terrain = d.terrain;
    meshes.push({
      id, position, points, label: e.label || id, color: e.color,
      status: e.status, source: e.source,
      terrain: terrain && { datum: terrain.datum, attribution: terrain.attribution, exaggeration: terrain.exaggeration }
    });
  }
  if (!meshes.length) throw Error('No visible physical mesh entities');
  return { meshes, selected: world.selected, revision: world.revision };
}

function glbModel(bytes) {
  if (bytes.toString('ascii', 0, 4) !== 'glTF' || bytes.readUInt32LE(4) !== 2 ||
      bytes.readUInt32LE(8) !== bytes.length || bytes.toString('ascii', 16, 20) !== 'JSON')
    throw Error('Expected a GLB 2.0 file');
  const json = JSON.parse(bytes.toString('utf8', 20, 20 + bytes.readUInt32LE(12)));
  for (const resource of [...json.buffers ?? [], ...json.images ?? []]) {
    if (resource.uri != null && !resource.uri.startsWith('data:'))
      throw Error('Embed all GLB buffers and textures before rendering');
  }
  return { glb: bytes.toString('base64'), credit: json.asset?.copyright };
}

async function main([input, flag, output, ...extra]) {
  if (!input || flag !== '-o' || !output?.endsWith('.html') || extra.length) throw Error(usage);
  const bytes = await readFile(input);
  const model = /\.glb$/i.test(input) ? glbModel(bytes) : worldModel(bytes);
  model.name = basename(input);
  const [template, license, bundle] = await Promise.all([
    readFile(new URL('viewer.html', import.meta.url), 'utf8'),
    readFile(new URL('node_modules/three/LICENSE', import.meta.url), 'utf8'),
    build({ absWorkingDir: import.meta.dirname, entryPoints: ['viewer.js'], bundle: true, minify: true, write: false })
  ]);
  const data = JSON.stringify(model).replaceAll('<', '\\u003c');
  const page = template.replace('<!--bundle-->', () =>
    `<!-- ${license} -->\n<script type="application/json" id="model">${data}</script>\n<script>${bundle.outputFiles[0].text}</script>`);
  await writeFile(output, page, { flag: 'wx' });
  console.log(pathToFileURL(resolve(output)).href);
}

main(process.argv.slice(2)).catch(error => {
  console.error(error.message);
  process.exitCode = 1;
});
