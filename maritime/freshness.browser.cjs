// NODE_PATH and CHROMIUM as for check.cjs; pass the path to the holo binary.
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join } = require("node:path");
const { chromium } = require("playwright-core");

const scopes = { ais: "tracks", registry: "linked", sanctions: "listed", ports: "ports" };
const fields = { ais: "vessels", registry: "edges", sanctions: "vessels", ports: "ports" };

async function check(browser, dir, source) {
  for (const [key, field] of Object.entries(fields)) {
    const path = join(dir, `${key}.json`);
    if (key === source) copyFileSync(join(__dirname, "data", `${key}.json`), path);
    else writeFileSync(path, JSON.stringify({ withheld: true, [field]: [] }));
  }
  const output = join(dir, `${source}.html`);
  execFileSync(process.argv[2], ["observe", "--offline", "--data", dir, "-o", output]);
  const page = await browser.newPage();
  const failures = [];
  page.on("pageerror", (error) => failures.push(error.message));
  // Simulate the most sensitive deployment: a loopback origin with a feed.
  await page.route("**/*", (route) => {
    if (route.request().url() === "http://127.0.0.1/")
      return route.fulfill({ contentType: "text/html", body: readFileSync(output) });
    failures.push(route.request().url());
    return route.abort();
  });
  await page.goto("http://127.0.0.1/");
  assert.deepEqual(failures, []);
  assert.match(await page.innerText("#sync"), /SCOPED SNAPSHOT/);
  assert.equal(await page.inputValue("#scope"), scopes[source]);
  assert.ok(await page.locator("#records button").count());
  await page.click("#coverage", { timeout: 5000 });
  assert.equal(await page.locator("#rights:modal #sources a:visible").count(), 1);
  assert.equal(await page.locator("#aisRights").isVisible(), source === "ais");
  assert.equal(await page.locator("#ukRights").isVisible(), source === "sanctions");
  await page.keyboard.press("Escape");
  assert.deepEqual(failures, []);
  await page.close();
}

(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
  const dir = mkdtempSync(join(tmpdir(), "holo-scoped-"));
  try {
    for (const source of Object.keys(fields)) await check(browser, dir, source);
    console.log("All four single-source exports rendered without feed requests");
  } finally {
    await browser.close();
    rmSync(dir, { recursive: true, force: true });
  }
})();
