import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

// Protocol doubles only. Execute the trusted fixture in Node to check both inputs.
test("CLI protocols, missing Blood, and failures", t => {
  const bin = mkdtempSync(join(tmpdir(), "parity-test-"));
  t.after(() => rmSync(bin, { recursive: true, force: true }));
  function install(name, body) {
    writeFileSync(join(bin, name), `#!${process.execPath}
const assert = require("node:assert/strict");
const args = process.argv.slice(2);
${body}`, { mode: 0o755 });
  }
  function check(env = {}) {
    const script = fileURLToPath(new URL("parity.mjs", import.meta.url));
    const run = spawnSync(process.execPath, [script], {
      env: { PATH: bin, TMPDIR: bin, ...env }, encoding: "utf8",
    });
    assert.ifError(run.error);
    assert.ok(!readdirSync(bin).some(name => name.startsWith("holo-parity-")));
    return run;
  }

  assert.equal(check().status, 1);
  install("holo", `
    const fs = require("node:fs");
    assert.equal(args[0], "--root");
    const marker = args[1] + "/opened";
    if (args[2] === "open") fs.writeFileSync(marker, "");
    else {
      assert.equal(args[2], "script");
      assert.ok(fs.existsSync(marker));
      const result = Function(fs.readFileSync(args[3], "utf8"))();
      if (process.env.BAD_BASELINE) result.ids.reverse();
      console.log(JSON.stringify({result}));
    }`);
  const skipped = check();
  assert.equal(skipped.status, 0, skipped.stderr);
  assert.match(skipped.stdout, /SKIP Blood/);
  assert.equal(check({ BAD_BASELINE: "1" }).status, 1);
  assert.equal(check({ REQUIRE_BLOOD: "1" }).status, 1);
  assert.equal(check({ PSYCHOSCRIPT_BLOOD: "missing" }).status, 1);

  install("psychoscript-blood", `
    assert.equal(args[0], "--eval");
    const value = Function(args[1])();
    if (process.env.WRONG) value.metadata.ready = 1;
    console.log(JSON.stringify({ok: !process.env.ERROR, value}));`);
  const match = check();
  assert.equal(match.status, 0, match.stderr);
  assert.match(match.stdout, /PASS Blood/);
  assert.equal(check({ WRONG: "1" }).status, 1);
  assert.equal(check({ ERROR: "1" }).status, 1);
  install("psychoscript-blood", `console.log("invalid JSON");`);
  assert.equal(check().status, 1);
  install("psychoscript-blood", `process.exit(2);`);
  assert.equal(check().status, 1);
  writeFileSync(join(bin, "psychoscript-blood"), "#!/missing/interpreter\n");
  assert.equal(check().status, 1);
});
