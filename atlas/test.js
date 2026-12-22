import test from 'node:test';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdirSync} from 'node:fs';
import {chromium} from 'playwright';
import {records,current,trails} from './geo.js';

test('track timing, geographic coordinates and gaps', () => {
  const track = {kind:'track',position:[0,0,1],data:{geo:true,breaks:[2],
    samples:[[1,0,0,0],[2,1,0,-1],[3,0,1,-1]]}};
  const result = records({entities:{
    track, missing:{...track,data:{...track.data,missing:true}},
    graph:{...track,data:{...track.data,graph_only:true}},
    node:{kind:'node',data:{geometry:{type:'Point',coordinates:[10,12,100]}}},
  }});
  assert.equal(result.length,2);
  const samples = result[0].samples;
  assert.equal(current(samples,0),undefined);
  assert.deepEqual(current(samples,1.9).point,[0,0]);
  assert.deepEqual(current(samples,2).point,[90,0]);
  assert.deepEqual(trails(samples,3),[[[0,0],[90,0]]]);
  assert.deepEqual(result[1].samples[0].point,[10,12]);
});

test('Baltic workspace', {skip:!process.env.BALTIC}, async t => {
  mkdirSync('.local',{recursive:true});
  const server = spawn(process.execPath,['serve.js',process.env.BALTIC],{stdio:['ignore','pipe','inherit']});
  t.after(()=>server.kill());
  const url = String((await once(server.stdout,'data'))[0]).trim();
  assert.equal((await fetch(new URL('/world',url))).status,404);
  assert.equal((await fetch(url+'world',{method:'POST'})).status,404);
  assert.equal((await fetch(url+'serve.js')).status,404);
  const browser = await chromium.launch({args:['--enable-unsafe-swiftshader']});
  t.after(()=>browser.close());
  const page = await browser.newPage({viewport:{width:1390,height:850}});
  const errors = [], remote = [];
  page.on('pageerror',e=>errors.push(e.message));
  page.on('console',m=>{
    if (m.type()==='error') errors.push(m.text());
  });
  page.on('request',req=>{
    if (req.url().startsWith('https:')) remote.push(req.url());
  });
  page.setDefaultTimeout(30000);
  await page.goto(url);
  await page.evaluate(async()=>{window.map=(await import('./app.js')).map});
  const ready = async () => {
    await page.waitForFunction(()=>map.loaded() && !map.isMoving());
    await page.evaluate(()=>new Promise(resolve=>{
      map.once('idle',()=>resolve());
      map.triggerRepaint();
    }));
  };
  try {
    await ready();
    await page.screenshot({path:'.local/atlas.png'});
    assert.equal(await page.textContent('#name'),'YVIKA');
    await page.click('#close');
    await page.mouse.click(695,423);
    await page.waitForSelector('#inspector:visible');
    await page.fill('#search','9252967');
    await page.press('#search','Enter');
    assert.equal(await page.textContent('#name'),'YVIKA');
    await page.click('#play');
    await page.waitForFunction(()=>document.querySelector('#scrub').valueAsNumber < +document.querySelector('#scrub').max);
    await page.click('#latest');
    await page.fill('#search','port:WPI-100');
    await page.press('#search','Enter');
    assert.equal(await page.textContent('#id'),'port:WPI-100');
    const ports = page.getByRole('checkbox',{name:/port/i});
    await ports.uncheck();
    assert.equal(await page.isVisible('#inspector'),false);
    await ports.check();
    await page.fill('#search','9252967');
    await page.press('#search','Enter');
    await page.uncheck('#groups input:first-child');
    assert.equal(await page.isVisible('#inspector'),false);
    await page.check('#groups input:first-child');
    await page.fill('#search','');
    await page.click('#globe');
    await ready();
    await page.screenshot({path:'.local/globe.png'});
    await page.click('#streets');
    await page.click('[value=cancel]');
    await ready();
    assert.deepEqual(remote,[]);
    const planet = 'https://tiles.openfreemap.org/planet';
    await page.route(planet,route=>route.fulfill({
      json:{tiles:['https://example.org/{z}/{x}/{y}.pbf']},
      headers:{'access-control-allow-origin':'*'},
    }));
    await page.click('#streets');
    await page.click('#allow');
    await page.waitForSelector('#notice:visible');
    assert.ok(await page.isChecked('#local'));
    assert.deepEqual(remote,[planet]);
    await page.unroute(planet);
    if (process.env.PUBLIC_TILES === '1') {
      await page.evaluate(async()=> (await import('./app.js')).map.jumpTo({center:[24.94,60.17],zoom:15}) && true);
      await page.click('#buildings');
      await page.click('#allow');
      await page.waitForFunction(()=>!!map.getLayer('blocks'));
      await ready();
      await page.screenshot({path:'.local/streets.png'});
      assert.ok(await page.evaluate(async()=> (await import('./app.js')).map.queryRenderedFeatures({layers:['blocks']}).length));
      await page.setViewportSize({width:1024,height:720});
      await page.evaluate(()=> map.jumpTo({center:[7.9,46.5],zoom:8,pitch:0}) && true);
      await page.click('#imagery');
      await ready();
      await page.click('#terrain');
      await page.waitForFunction(()=>map.getTerrain() && map.queryTerrainElevation(map.getCenter()) > 0 && !map.isMoving());
      await page.screenshot({path:'.local/terrain.png'});
      assert.ok(remote.some(u=>u.includes('gibs.earthdata')));
      assert.ok(remote.some(u=>u.includes('elevation-tiles-prod')));
      await page.click('#network');
      await ready();
    }
    assert.deepEqual(errors,[]);
  } finally {
    if (errors.length) console.error(errors.slice(0,4));
  }
});
