// node compose/check.cjs seismic.html harmonics.html (requires playwright-core)
const { chromium } = require("playwright-core");
const { pathToFileURL } = require("node:url");
const assert = require("node:assert/strict");

async function check(browser, file, math) {
  const page = await browser.newPage({
    offline: true,
    reducedMotion: "reduce",
  });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("request", (r) => {
    if (/^https?:/.test(r.url())) errors.push(r.url());
  });
  await page.goto(pathToFileURL(file).href);
  await page.waitForSelector("#records button");
  const text = (id) => page.innerText("#" + id);
  const pixels = () => page.locator("#stage").evaluate((c) => c.toDataURL());
  const slide = (id, value) =>
    page.locator("#" + id).evaluate((e, v) => {
      e.value = v;
      e.dispatchEvent(new Event("input"));
    }, value);
  if (!math) {
    assert.equal(await text("count"), "928 / 928");
    await page.fill("#search", "us7000u7ci");
    assert.equal(await text("count"), "1 / 928");
    await page.click("#records button");
    await page.fill("#search", "");
    await slide("cutoff", 5.9);
    assert.match(await text("selected"), /filtered/);
    await slide("cutoff", 2.5);
  }
  const selection = await text("detail");
  const frames = new Set();
  for (const button of await page.locator("#views button").all()) {
    await button.click();
    assert.equal(await text("detail"), selection);
    frames.add(await pixels());
  }
  assert.equal(frames.size, math ? 2 : 4);
  await slide("clock", 0.25);
  assert(!frames.has(await pixels()));
  if (!math) assert.match(await text("selected"), /filtered/);
  await page.click("#play");
  await page.waitForFunction(
    () => +document.querySelector("#clock").value > 0.26,
  );
  await page.click("#play");
  for (const id of ["recipe", "program", "save"]) {
    const [download] = await Promise.all([
      page.waitForEvent("download"),
      page.click("#" + id),
    ]);
    assert.equal(await download.failure(), null);
  }
  for (const width of [768, 390, 320]) {
    await page.setViewportSize({ width, height: 740 });
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
      `overflow at ${width}`,
    );
  }
  assert.equal(await text("status"), "");
  assert.deepEqual(errors, []);
  await page.close();
  console.log("Passed:", file);
}

(async () => {
  const browser = await chromium.launch({
    executablePath: process.env.CHROMIUM,
  });
  try {
    await check(browser, process.argv[2], false);
    await check(browser, process.argv[3], true);
  } finally {
    await browser.close();
  }
})();
