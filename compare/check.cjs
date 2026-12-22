// node compare/check.cjs target/release/holo [screenshot.png]
const { chromium } = require("playwright-core");
const { execFileSync } = require("node:child_process");
const { mkdtempSync, rmSync } = require("node:fs");
const { join } = require("node:path");
const { tmpdir } = require("node:os");
const { pathToFileURL } = require("node:url");
const assert = require("node:assert/strict");

async function check(browser, root) {
  const run = (...args) => JSON.parse(execFileSync(process.argv[2], ["--root", root, ...args]));
  const file = join(root, "review.html");
  run("compare", "vision/examples/aral/result", "-o", file, "--title", "Aral Sea",
      "--before", "25 Aug 2000", "--after", "19 Aug 2014", "--credit", "NASA Earth Observatory");
  const page = await browser.newPage({offline:true});
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("request", r => { if(/^https?:/.test(r.url())) errors.push(r.url()); });
  await page.goto(pathToFileURL(file).href);
  await page.waitForFunction(() => document.querySelector("#scale").textContent === "100%");
  assert.equal(await page.innerText("#percent"), "9.36%");
  if (process.argv[3]) await page.screenshot({path:process.argv[3]});
  await page.press("#divider", "ArrowLeft");
  assert.equal(await page.getAttribute("#divider","aria-valuenow"), "46");
  await page.click('[data-mode="change"]');
  await page.click("#more");
  await page.click("canvas");
  await page.fill("textarea", "Inspect center </script> & verify source");
  await page.click("form button");
  assert.equal(await page.locator("#notes li").count(), 1);
  const download = page.waitForEvent("download");
  await page.click("#export");
  const plan = join(root, "case.json");
  await (await download).saveAs(plan);
  run("run", plan);
  const {world} = run("export");
  assert.equal(world.view, "graph");
  assert.match(world.entities["note:1"].label, /Inspect center/);
  assert.deepEqual(world.entities["note:1"].links, ["image:before","image:after"]);
  await page.setViewportSize({width:375,height:740});
  assert.ok(await page.evaluate(() => document.body.scrollWidth <= innerWidth));
  assert.deepEqual(errors, []);
}

(async () => {
  const browser = await chromium.launch({executablePath:process.env.CHROMIUM});
  const root = mkdtempSync(join(tmpdir(),"holo-review-"));
  try { await check(browser,root); }
  finally { await browser.close(); rmSync(root,{recursive:true,force:true}); }
})().catch(e => {console.error(e);process.exitCode=1;});
