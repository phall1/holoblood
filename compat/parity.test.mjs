import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { compareCase } from "./parity.mjs";

function sandbox(t) {
  const bin = mkdtempSync(join(tmpdir(), "parity-test-"));
  t.after(() => rmSync(bin, { recursive: true, force: true }));
  return bin;
}

const debug = fileURLToPath(new URL("../target/debug/holo", import.meta.url));
const name = process.env.HOLO ?? debug;
const holo = name.includes("/") ? name : process.env.PATH.split(delimiter)
  .map(dir => join(dir, name)).find(existsSync) ?? name;
test("Rust CLI contract and strict availability", {
  skip: process.env.HOLO === undefined && !existsSync(holo) && "build holo or set HOLO",
}, t => {
  const bin = sandbox(t);
  const script = fileURLToPath(new URL("parity.mjs", import.meta.url));
  function check(env = {}) {
    const before = readdirSync(bin);
    const child = spawnSync(process.execPath, [script], {
      env: { HOLO: holo, PATH: bin, TMPDIR: bin, ...env }, encoding: "utf8",
    });
    assert.ifError(child.error);
    assert.deepEqual(readdirSync(bin), before);
    return child;
  }
  const skipped = check();
  assert.equal(skipped.status, 0, skipped.stderr);
  assert.match(skipped.stdout, /PASS Rust/);
  assert.match(skipped.stdout, /SKIP Blood/);
  assert.equal(check({ REQUIRE_BLOOD: "1" }).status, 1);
  assert.equal(check({ PSYCHOSCRIPT_BLOOD: "missing" }).status, 1);
  assert.equal(check({ HOLO: "missing" }).status, 1);
  symlinkSync("missing", join(bin, "psychoscript-blood"));
  const broken = check();
  assert.equal(broken.status, 1);
  assert.match(broken.stderr, /psychoscript-blood ENOENT/);
});

// Fixed protocol responses only; no VM parity is inferred from this test.
test("Blood CLI must match the source, exit status, JSON types and diagnostics", t => {
  const bin = sandbox(t);
  const path = join(bin, "psychoscript-blood");
  const success = { source: "return [true];", value: [true] };
  const failure = {
    source: 'throw new TypeError("contract");',
    error: { kind: "ExecutionFailure", message: "TypeError: contract", line: 1, col: 7 },
  };
  function response(item, envelope, status) {
    writeFileSync(path, `#!${process.execPath}
require("node:assert/strict").deepEqual(process.argv.slice(2), ["--eval", ${JSON.stringify(item.source)}]);
console.log(${JSON.stringify(JSON.stringify(envelope))});
process.exitCode = ${status};
`, { mode: 0o755 });
    compareCase(path, item);
  }
  const ok = { ok: true, value: success.value };
  const err = { ok: false, ...failure.error };
  response(success, ok, 0);
  response(failure, err, 1);
  assert.throws(() => response(success, { ...ok, value: [1] }, 0));
  assert.throws(() => response(success, { ...ok, suspended: true }, 0));
  assert.throws(() => response(success, ok, 1));
  assert.throws(() => response(failure, err, 0));
  assert.throws(() => response(failure, { ...err, col: 2 }, 1));
  assert.throws(() => response(failure, { ...err, kind: "ParseError" }, 1));
  assert.throws(() => response(failure, { ...err, message: "wrong" }, 1));
  assert.throws(() => response(success, undefined, 0), SyntaxError);
  writeFileSync(path, "#!/missing/interpreter\n");
  assert.throws(() => compareCase(path, success), { code: "ENOENT" });
});
