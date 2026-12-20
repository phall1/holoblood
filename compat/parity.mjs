import { deepStrictEqual } from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { fileURLToPath } from "node:url";

const fixture = fileURLToPath(new URL("smoke.js", import.meta.url));
const expected = {
  ids: ["north", "south"],
  totals: [5, 1, -1],
  metadata: { title: "Δ", selected: null, ready: true },
};

function run(executable, args) {
  const child = spawnSync(executable, args, { encoding: "utf8", timeout: 15000 });
  if (child.error) throw child.error;
  if (child.status !== 0) {
    throw new Error(`${executable} failed (${child.signal ?? child.status}): ${child.stderr} ${child.stdout}`);
  }
  return child.stdout;
}

function baseline() {
  const root = mkdtempSync(join(tmpdir(), "holo-parity-"));
  const holo = process.env.HOLO ?? "holo";
  try {
    run(holo, ["--root", root, "open"]);
    const output = run(holo, ["--root", root, "script", fixture]);
    const { result } = JSON.parse(output);
    deepStrictEqual(result, expected);
    console.log("PASS Rust: holo script");
    return result;
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

function compare(result) {
  const blood = process.env.PSYCHOSCRIPT_BLOOD ?? "psychoscript-blood";
  const source = readFileSync(fixture, "utf8");
  let output;
  try {
    output = run(blood, ["--eval", source]);
  } catch (error) {
    if (error.code !== "ENOENT" || process.env.PSYCHOSCRIPT_BLOOD !== undefined ||
        process.env.REQUIRE_BLOOD === "1") throw error;
    // A present launcher with a missing interpreter also yields ENOENT.
    if (process.env.PATH?.split(delimiter).some(dir => existsSync(join(dir, blood)))) throw error;
    console.log("SKIP Blood: psychoscript-blood unavailable; parity unverified");
    return;
  }
  const envelope = JSON.parse(output);
  if (envelope.ok !== true || envelope.suspended) throw new Error(output);
  deepStrictEqual(envelope.value, result);
  console.log("PASS Blood: result matches Rust");
}

try {
  compare(baseline());
} catch (error) {
  console.error(`FAIL ${error.message}`);
  process.exitCode = 1;
}
