// End-to-end check: node maritime/check.cjs target/debug/holo
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { mkdtempSync, readFileSync, rmSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const run = (...args) =>
  JSON.parse(
    execFileSync(process.argv[2], ["observe", ...args], { encoding: "utf8" }),
  );

function verifyQueries(dir) {
  const route = ["--from", "designation:RUS2187", "--to", "company:56398"];
  const result = run(...route);
  assert.deepEqual(result.path.ids, [
    "designation:RUS2187",
    "imo:9144782",
    "company:56398",
  ]);
  assert.match(result.path.edges[1].reference, /24076/);
  assert.equal(run(...route, "--exclude", "registry").path, null);
  assert.equal(run(...route, "--at", "1722384001").path, null);
  const early = run("--known-at", "1");
  assert.equal(early.vessels, 0);
  assert.equal(early.traversable, 0);
  const jump = run("--from", "imo:9231468").entity.breaks;
  assert(jump.some((g) => g.seconds === 230 && g.km > 300));
  const history = join(dir, "historical.html");
  const record = run(
    "--from",
    "imo:9252967",
    "--at",
    String(result.first - 1),
    "-o",
    history,
  );
  assert.equal(record.entity.location, null);
  const file = join(dir, "map.html");
  const report = run("-o", file);
  const atlas = readFileSync(join(__dirname, "atlas.json"), "utf8").trim();
  assert.ok(readFileSync(file, "utf8").includes(atlas), "Missing offline atlas");
  assert(report.matched > 0);
  assert.match(report.sources.ais.license, /creativecommons/);
  assert(run("--proximity").traversable > report.traversable);
  return { file, history, report };
}

async function checkPage(browser, { file, history, report }) {
  const page = await browser.newPage({
    offline: true,
    viewport: { width: 1400, height: 900 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("request", (r) => {
    if (r.url().startsWith("http")) errors.push(r.url());
  });
  page.setDefaultTimeout(5000);
  await page.goto(pathToFileURL(history).href);
  assert.match(await page.innerText("#details"), /No AIS position/);
  await page.click("#latest");
  assert.doesNotMatch(await page.innerText("#details"), /No AIS position/);
  await page.goto(pathToFileURL(file).href);
  assert.equal(await page.locator("#records button").count(), report.matched);
  await page.waitForFunction(() => document.querySelector("#map").width > 300);
  await page.click("#coverage");
  assert.equal(await page.locator("#rights:modal #sources a").count(), 4);
  await page.keyboard.press("Escape");
  assert.equal(await page.locator("#rights").isVisible(), false);
  assert.ok(await page.locator("#activity i").evaluateAll(bars =>
    bars.some(bar => bar.offsetHeight > 0)));
  await page.click("#expand");
  assert.equal(await page.locator("#catalog").isVisible(), false);
  await page.locator("#map").press("ArrowRight");
  await page.locator("#map").press("+");
  await page.click("#farther");
  await page.click("#expand");
  await page.click("#reset");
  await page.click("#play");
  await page.waitForFunction(
    () => document.querySelector("#play").textContent === "Pause",
  );
  await page.click("#latest");
  await page.selectOption("#scope", "interrupted");
  await page.fill("#search", "GOLD TIDE");
  await page.click("#records button");
  assert.match(await page.innerText("#details"), /Track break.*230 s/);
  await page.selectOption("#scope", "nodes");
  await page.fill("#search", "designation:RUS2187");
  await page.click("#records button");
  await page.click("#network");
  assert.equal(await page.locator("#tools").isVisible(), false);
  await page.click("#pin");
  assert.match(await page.innerText("#graph"), /BODHI/i);
  await page.fill("#search", "company:56398");
  await page.click("#records button");
  assert.match(await page.innerText("#route"), /24076/);
  await page.check("#ignore");
  assert.match(await page.innerText("#route"), /No path/);
  await page.uncheck("#ignore");
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    page.click("#export"),
  ]);
  const payload = JSON.parse(readFileSync(await download.path(), "utf8"));
  assert.equal(payload.route.ids[1], "imo:9144782");
  for (const width of [1040, 768, 390, 320]) {
    await page.setViewportSize({ width, height: 780 });
    await page.click("#geo");
    assert.ok(await page.locator("#map").isVisible());
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
      `map overflow ${width}`);
    await page.click("#network");
    assert.equal(await page.textContent("#identity"), "company:56398");
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
      `overflow ${width}`,
    );
  }
  assert.deepEqual(errors, []);
  await page.close();
}

(async () => {
  const dir = mkdtempSync(join(tmpdir(), "holo-observe-"));
  try {
    const files = verifyQueries(dir);
    const browser = await chromium.launch({
      executablePath: process.env.CHROMIUM,
    });
    try {
      await checkPage(browser, files);
    } finally {
      await browser.close();
    }
    console.log(
      "Maritime CLI, historical position cutoff, graph, export and offline browser checks passed",
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
})();
