import {createServer} from 'node:http';
import {readFileSync} from 'node:fs';
import {randomUUID} from 'node:crypto';

const [file, port = '0'] = process.argv.slice(2);
if (!file || file === '--help') {
  console.log('Usage: node atlas/serve.js WORLD_OR_SESSION.json [PORT]');
  process.exit(file ? 0 : 1);
}
const input = JSON.parse(readFileSync(file, 'utf8'));
const world = input.format === 'holorune.world/1' ? input.world : input.current ?? input;
if (!world?.entities || typeof world.entities !== 'object' || Array.isArray(world.entities)) {
  throw Error('Expected a HoloRune world export or .session.json');
}

const read = name => readFileSync(new URL(name, import.meta.url));
const assets = new Map([
  ['', ['text/html', read('index.html')]],
  ['world', ['application/json', JSON.stringify(world)]],
  ['countries', ['application/json', read('countries.json')]],
  ['places', ['application/json', read('places.json')]],
  ['credits', ['text/plain', read('credits.txt')]],
]);
for (const name of ['app.js', 'geo.js', 'style.js', 'atlas.css', 'maplibre-gl.js', 'maplibre-gl.css']) {
  const path = name.startsWith('maplibre') ? `node_modules/maplibre-gl/dist/${name}` : name;
  assets.set(name, [name.endsWith('.js') ? 'text/javascript' : 'text/css', read(path)]);
}

const prefix = `/${randomUUID()}/`;
const server = createServer((req, res) => {
  const asset = req.url.startsWith(prefix) && assets.get(req.url.slice(prefix.length));
  if (req.method !== 'GET' || req.headers.host !== `127.0.0.1:${server.address().port}` || !asset) {
    return res.writeHead(404).end();
  }
  res.writeHead(200, {
    'Content-Type': `${asset[0]}; charset=utf-8`,
    'Cache-Control': 'no-store',
    'Referrer-Policy': 'no-referrer',
    'Cross-Origin-Resource-Policy': 'same-origin',
    'X-Content-Type-Options': 'nosniff',
    'Content-Security-Policy': "default-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'; worker-src blob:; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https://gibs.earthdata.nasa.gov https://s3.amazonaws.com/elevation-tiles-prod/; connect-src 'self' blob: https://tiles.openfreemap.org https://gibs.earthdata.nasa.gov https://s3.amazonaws.com/elevation-tiles-prod/",
  });
  res.end(asset[1]);
});
server.listen(Number(port), '127.0.0.1', () => {
  console.log(`http://127.0.0.1:${server.address().port}${prefix}`);
});
