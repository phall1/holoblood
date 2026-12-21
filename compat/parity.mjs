import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { lstatSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";

const cases = [
  {
    source: readFileSync(new URL("smoke.js", import.meta.url), "utf8"),
    value: {
      bytes: [255, 42, 255, 0],
      ids: ["north", "south"],
      totals: [5, 1, -1],
      metadata: { title: "Δ", selected: null, ready: true },
    },
  },
  {
    source: String.raw`return ["north:12", "south:7", "west:x"]
      .map(s => /^([a-z]+):(\d+)$/.exec(s))
      .map(m => m ? [m[1], Number(m[2])] : null);`,
    value: [["north", 12], ["south", 7], null],
  },
  {
    // Mirror the nested parse in upstream tests/api.rs, returning only shallow data.
    source: `const parse = n => [
      JSON.parse("[".repeat(n) + "]".repeat(n)).length,
      typeof JSON.parse('{"a":'.repeat(n) + "1" + "}".repeat(n)).a
    ];
    return [1].map(() => parse(256))[0];`,
    value: [1, "object"],
  },
  {
    source: 'throw new TypeError("contract");',
    error: { kind: "ExecutionFailure", message: "TypeError: contract", line: 1, col: 7 },
  },
  {
    source: "return new Uint8Array([42]);",
    error: {
      kind: "InvalidDataValue",
      message: "A Uint8Array cannot cross to the host",
      line: 0, col: 0,
    },
  },
];

function run(executable, args, input, status = 0) {
  const child = spawnSync(executable, args, {
    input, encoding: "utf8", timeout: 15000, killSignal: "SIGKILL",
  });
  if (child.error) throw child.error;
  assert.equal(child.status, status,
    `${executable} (${child.signal ?? child.status}): ${child.stderr} ${child.stdout}`);
  return child;
}

function diagnostic(kind, message, line, col) {
  // Ignore stack frames and the optional type prefix and advice on host conversion errors.
  let first = message.split("\n")[0];
  if (kind === "InvalidDataValue") first = first.replace(/^TypeError: /, "").split(";")[0];
  return { kind, message: first, line, col };
}

function rustCase(holo, { source, error, value }) {
  const child = holo(["script", "-"], source, error ? 1 : 0);
  if (!error) {
    const { result } = JSON.parse(child.stdout);
    assert.deepEqual(result, value);
    return { source, value: result };
  }
  const text = JSON.parse(child.stderr).error;
  const parts = /^PsychoScript (\w+)(?: at (\d+):(\d+))?: (.+)/.exec(text);
  assert.ok(parts, text);
  const [, kind, line = 0, col = 0, message] = parts;
  const actual = diagnostic(kind, message, Number(line), Number(col));
  assert.deepEqual(actual, error);
  return { source, error: actual };
}

function persistedWorld(holo) {
  const write = holo(["script", "-"], `
    world.graph("north", {position: [1,2,-3], label: "Δ"});
    world.graph("south", {position: [4,-1,2], links: ["north"]});
    world.select("south");
    return world.get("south").links;
  `);
  const receipt = JSON.parse(write.stdout);
  assert.equal(receipt.committed, true);
  assert.deepEqual(receipt.result, ["north"]);
  const snapshot = JSON.parse(holo(["export"]).stdout);
  assert.equal(snapshot.format, "holorune.world/1");
  assert.equal(snapshot.world.revision, 1);
  assert.equal(snapshot.world.selected, "south");
  assert.deepEqual(snapshot.world.entities.south.links, ["north"]);
  return snapshot;
}

function rollback(holo, snapshot) {
  const stage = 'world.remove("north");';
  for (const [code, reason] of [
    [stage + 'throw new Error("rollback");', /^PsychoScript ExecutionFailure .*Error: rollback/],
    [stage + "while (true) {}", /^PsychoScript StepExceeded: .*2000000/],
    [stage + 'return "x".repeat(4194305);', /^PsychoScript ResultLimitExceeded: .*4194304/],
    [" ".repeat(262144) + stage, /^PsychoScript ParseError: .*262144 bytes/],
  ]) {
    const child = holo(["script", "-"], code, 1);
    assert.match(JSON.parse(child.stderr).error, reason);
    assert.deepEqual(JSON.parse(holo(["export"]).stdout), snapshot);
  }
}

function baseline() {
  const root = mkdtempSync(join(tmpdir(), "holo-parity-"));
  const holo = (args, input, status) =>
    run(process.env.HOLO ?? "holo", ["--root", root, ...args], input, status);
  try {
    holo(["open"]);
    const snapshot = persistedWorld(holo);
    rollback(holo, snapshot);
    const replay = {
      source: `const saved = ${JSON.stringify(snapshot)};
        const selected = saved.world.entities[saved.world.selected];
        const peer = saved.world.entities[selected.links[0]];
        return [saved.format, selected.position, peer.label, peer.position];`,
      value: ["holorune.world/1", [4, -1, 2], "Δ", [1, 2, -3]],
    };
    const results = [...cases, replay].map(item => rustCase(holo, item));
    assert.deepEqual(JSON.parse(holo(["export"]).stdout), snapshot);
    console.log("PASS Rust: values, typed arrays, errors, caps, persistence and rollback");
    return results;
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

export function compareCase(blood, { source, error, value }) {
  const child = run(blood, ["--eval", source], undefined, error ? 1 : 0);
  const out = JSON.parse(child.stdout);
  assert.equal(out.ok, !error);
  assert.equal(out.suspended ?? false, false);
  if (error) assert.deepEqual(diagnostic(out.kind, out.message, out.line, out.col), error);
  else assert.deepEqual(out.value, value);
}

function compare(results) {
  const blood = process.env.PSYCHOSCRIPT_BLOOD ?? "psychoscript-blood";
  if (process.env.PSYCHOSCRIPT_BLOOD === undefined && process.env.REQUIRE_BLOOD !== "1" &&
      !process.env.PATH?.split(delimiter).some(dir =>
        lstatSync(join(dir, blood), { throwIfNoEntry: false }))) {
    console.log("SKIP Blood: psychoscript-blood unavailable; parity unverified");
    return;
  }
  for (const item of results) compareCase(blood, item);
  console.log("PASS Blood CLI: values, typed arrays, errors and world replay match Rust");
  console.log("SKIP Blood host: cancellation, configured caps and world transactions unverified");
}

if (import.meta.main ?? process.argv[1] === import.meta.filename) {
  try {
    compare(baseline());
  } catch (error) {
    console.error(`FAIL ${error.message}`);
    process.exitCode = 1;
  }
}
