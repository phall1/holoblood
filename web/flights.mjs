import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {initSync} from "../site/holoblood.js";
import {createRuntime} from "../site/runtime.js";
import {DAY,flightFeed,schedule,timeline} from "../site/flights.js";

initSync({module:readFileSync("site/holoblood_bg.wasm")});
const flights=schedule();
assert.deepEqual(flights,schedule(42));
assert.notEqual(flights[0].departure,schedule(43)[0].departure);
assert.equal(new Set(flights.map(f=>f.id)).size,1356);
const runtime=await createRuntime(), feed=flightFeed(runtime,flights);
for (const t of [0,1,43200,86399]) {
  const frame=feed.sample(t);
  assert.equal(frame,feed.sample(t));
  assert.deepEqual(frame,feed.sample(t+DAY));
  flights.forEach((f,i)=>{
    const age=(t+DAY-f.departure)%DAY;
    assert.equal(frame.active[i],Number(age<f.duration));
    assert.equal(frame.progress[i],age/f.duration);
    assert.ok(Math.abs(frame.lon[i])<=180 && Math.abs(frame.lat[i])<=90);
  });
}
const index=flights.findIndex(f=>f.departure+f.duration>DAY && Math.abs(f.a.lon-f.b.lon)>180);
const f=flights[index], departure=feed.sample(f.departure);
assert.ok(Math.abs(departure.lon[index]-f.a.lon)<1e-8);
assert.ok(Math.abs(departure.lat[index]-f.a.lat)<1e-8);
const arrival=feed.sample(f.departure+f.duration);
assert.equal(arrival.active[index],0);
assert.ok(Math.abs(arrival.lon[index]-f.b.lon)<1e-8);
assert.ok(Math.abs(arrival.lat[index]-f.b.lat)<1e-8);

let now=DAY*2;
const clock=timeline(()=>now);
clock.replay();
now++;
assert.equal(clock.read().time,DAY+1800);
clock.seek(now-100);
now+=10;
assert.equal(clock.read().time,now-110);
clock.rate(60);
clock.toggle();
now+=2;
assert.ok(clock.read().live);
const live=clock.read().time;
clock.toggle();
now+=5;
assert.equal(clock.read().time,live);
clock.follow();
assert.equal(clock.read().time,now);
const current=feed.sample(now);
clock.seek(now);
assert.equal(feed.sample(clock.read().time),current);

for (const [name,source] of Object.entries(JSON.parse(readFileSync("site/gallery.json")))) {
  assert.equal(source,readFileSync(`demo/${name}.js`,"utf8"));
}
const timings=[];
for (let i=0;i<2100;i++) {
  const start=performance.now();
  feed.sample(i*30);
  if (i>=100) timings.push(performance.now()-start);
}
timings.sort((a,b)=>a-b);
console.log(`Wasm + output transfer, ${flights.length} flights, 2000 frames: median ${timings[1000].toFixed(3)} ms, p95 ${timings[1900].toFixed(3)} ms`);
runtime.dispose();
