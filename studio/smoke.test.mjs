import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import test from 'node:test';
import { chromium } from 'playwright';

const studio = import.meta.dirname;

test('world mesh filtering, metadata escaping and overwrite protection', t => {
  const dir = mkdtempSync(join(studio, '.test-'));
  t.after(() => rmSync(dir, { recursive:true, force:true }));
  const input = join(dir, 'world.json');
  const output = join(dir, 'world.html');
  const points = [[0,0,0], [1,0,0], [0,1,0]];
  const mesh = { kind:'mesh', position:[2,3,4], data:{ points, properties:{ missing:'false' } } };
  const entities = {
    visible:{ ...mesh, label:'</script><script>unexpected()</script>' },
    hidden:{ ...mesh, hidden:true },
    graph:{ ...mesh, data:{ points, graph_only:true } },
    missing:{ ...mesh, data:{ points, properties:{ missing:true } } },
    node:{ kind:'node' }
  };
  writeFileSync(input, JSON.stringify({ format:'holorune.world/1', world:{ entities } }));
  const compile = () => execFileSync(process.execPath, [join(studio, 'render.mjs'), input, '-o', output], { stdio:'pipe' });
  compile();
  const html = readFileSync(output, 'utf8');
  const model = JSON.parse(html.match(/id="model">(.+?)<\/script>/s)[1]);
  assert.deepEqual(model.meshes.map(m => m.id), ['visible']);
  assert.deepEqual(model.meshes[0].position, mesh.position);
  assert.equal(model.meshes[0].label, entities.visible.label);
  assert.throws(compile, /EEXIST/);
  assert.equal(readFileSync(output, 'utf8'), html);
});

function rainier(dir) {
  const holo = process.env.HOLO || join(studio, '../target/debug/holo');
  const input = JSON.parse(readFileSync(join(studio, '../terrain/rainier.json')));
  execFileSync(holo, ['--root', dir, 'run', '-'], {
    input: JSON.stringify({ create:true, steps:[{ op:'terrain', input }] })
  });
  return execFileSync(holo, ['--root', dir, 'export']);
}

function triangleGLB() {
  const json = JSON.stringify({
    asset:{ version:'2.0' }, scenes:[{ nodes:[0] }], nodes:[{ mesh:0 }],
    meshes:[{ primitives:[{ attributes:{ POSITION:0 } }] }],
    accessors:[{ bufferView:0, componentType:5126, count:3, type:'VEC3', min:[-1,-1,0], max:[1,1,0] }],
    bufferViews:[{ buffer:0, byteLength:36 }], buffers:[{ byteLength:36 }]
  });
  const header = Buffer.from(json.padEnd(Math.ceil(json.length / 4) * 4));
  const ints = (...values) => Buffer.from(new Uint32Array(values).buffer);
  return Buffer.concat([
    ints(0x46546c67, 2, 64 + header.length, header.length, 0x4e4f534a), header,
    ints(36, 0x004e4942), Buffer.from(new Float32Array([-1,-1,0, 1,-1,0, 0,1,0]).buffer)
  ]);
}

async function coverage(page) {
  const download = page.waitForEvent('download');
  await page.click('#save');
  const png = readFileSync(await (await download).path());
  assert.equal(png.toString('ascii', 1, 4), 'PNG');
  return page.evaluate(async data => {
    const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${data}`)).blob());
    const ctx = new OffscreenCanvas(100, 100).getContext('2d');
    ctx.drawImage(image, 0, 0, 100, 100);
    const pixels = ctx.getImageData(0, 0, 100, 100).data;
    return pixels.filter((v, i) => i % 4 === 1 && v > 55).length;
  }, png.toString('base64'));
}

test('offline WebGL: Rainier world export and embedded GLB', async t => {
  const dir = mkdtempSync(join(studio, '.test-'));
  t.after(() => rmSync(dir, { recursive:true, force:true }));
  const browser = await chromium.launch({ args:['--enable-unsafe-swiftshader'] });
  t.after(() => browser.close());
  const page = await browser.newPage({ offline:true });
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  page.on('console', e => { if (e.type() === 'error') errors.push(e.text()); });
  page.on('request', r => { if (/^https?:/.test(r.url())) errors.push(r.url()); });
  for (const [name, data] of [['rainier.json', rainier(dir)], ['triangle.glb', triangleGLB()]]) {
    const input = join(dir, name);
    writeFileSync(input, data);
    execFileSync(process.execPath, [join(studio, 'render.mjs'), input, '-o', `${input}.html`]);
    await page.goto(pathToFileURL(`${input}.html`).href);
    await page.waitForFunction(() => !document.querySelector('#message').textContent);
    const full = await coverage(page);
    assert.ok(full > 700, `insufficient rendered area: ${full}/10000`);
    await page.click('canvas');
    assert.equal(await page.inputValue('#pick'), '0');
    await page.click('#focus');
    if (name === 'rainier.json') {
      assert.match(await page.textContent('#info'), /128 triangles/);
      assert.match(await page.textContent('#sources'), /U.S. Geological Survey/);
      const canvas = page.locator('canvas');
      const before = await canvas.screenshot();
      await page.mouse.move(400, 400);
      await page.mouse.down();
      await page.mouse.move(510, 460, { steps:3 });
      await page.mouse.up();
      assert.ok(!before.equals(await canvas.screenshot()), 'orbit should change the frame');
      await page.click('#fit');
      await page.fill('#cut', '50');
      const half = await coverage(page);
      assert.ok(half > full * .25 && half < full * .8, `${half} of ${full}`);
    }
  }
  assert.deepEqual(errors, []);
});
