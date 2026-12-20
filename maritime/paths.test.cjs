const test = require("node:test");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const fs = require("node:fs");
const source = fs.readFileSync(require.resolve("./paths.js"), "utf8");
const createPathIndex = vm.runInNewContext(`${source}\ncreatePathIndex`, {}, {filename: "paths.js"});

const nodes = ["a", "b", "c", "d", "isolated"].map(id => ({id}));
function link(from, to, fields) {
  return {from, to, relation: "link", reference: `${from}-${to}`, source: "s", ...fields};
}

test("BFS uses edge order for ties, respects direction and retains edge identity", () => {
  const edges = [link("c", "a"), link("a", "b"), link("b", "d"), link("c", "d"), link("b", "c")];
  const {shortest, neighbors} = createPathIndex(nodes, edges);
  const path = shortest("a", "d");
  assert.deepEqual([...path.ids], ["a", "c", "d"]);
  assert.equal(path.edges.length, 2);
  assert.equal(path.edges[0], edges[0]);
  assert.equal(path.edges[1], edges[3]);
  assert.deepEqual([...shortest("a", "d", {directed: true}).ids], ["a", "b", "d"]);
  assert.equal(shortest("d", "a", {directed: true}), null);
  assert.deepEqual([...neighbors("a", {directed: true})], [edges[1]]);
  assert.equal(shortest("a", "isolated"), null);
});

test("validity, observation and source filters apply independently at every hop", () => {
  const first = link("a", "b");
  const timed = link("b", "c", {since: 0, until: 10, observed: 20});
  const backup = link("b", "c", {source: "other", since: 10});
  const {shortest, neighbors} = createPathIndex(nodes, [first, timed, backup]);
  assert.deepEqual([...neighbors("c")], [timed, backup]);
  assert.equal(shortest("a", "c", {time: -1}), null);
  assert.equal(shortest("a", "c", {time: 0, knownAt: 20}).edges[1], timed);
  assert.equal(shortest("a", "c", {time: 9, knownAt: 19}), null);
  assert.equal(shortest("a", "c", {time: 10, knownAt: 0}).edges[1], backup);
  assert.equal(shortest("a", "c", {time: 10, excludeSources: ["other"]}), null);
  assert.deepEqual([...neighbors("c", {time: 0, knownAt: 19})], []);
  assert.deepEqual([...neighbors("c", {excludeSources: ["s"]})], [backup]);
  assert.equal(neighbors("c")[0], timed);
});

test("self loops appear once and hop limits include the last permitted layer", () => {
  const loop = link("a", "a", {until: 0});
  const ab = link("a", "b");
  const {shortest, neighbors} = createPathIndex(nodes, [loop, ab, link("b", "c")]);
  assert.deepEqual([...neighbors("a", {time: -1})], [loop, ab]);
  assert.deepEqual([...neighbors("a", {time: 0})], [ab]);
  assert.equal(neighbors("a", {maxHops: 0}).length, 0);
  const same = shortest("a", "a", {maxHops: 0});
  assert.deepEqual([...same.ids], ["a"]);
  assert.equal(same.edges.length, 0);
  assert.equal(shortest("a", "c", {maxHops: 1}), null);
  assert.equal(shortest("a", "c", {maxHops: 2}).edges.length, 2);
});

test("rejects invalid graph and query inputs even for trivial paths", () => {
  assert.throws(() => createPathIndex([...nodes, nodes[0]], []), /Duplicate/);
  assert.throws(() => createPathIndex(nodes, [link("a", "?")]), /Unknown/);
  for (const fields of [{since: NaN}, {until: Infinity}, {observed: null}, {since: 1, until: 1}, {since: 2, until: 1}]) {
    assert.throws(() => createPathIndex(nodes, [link("a", "b", fields)]), /since|until|observed/);
  }
  const {shortest, neighbors} = createPathIndex(nodes, []);
  assert.throws(() => neighbors("?"), /Unknown/);
  assert.throws(() => shortest("?", "?"), /Unknown/);
  assert.throws(() => shortest("a", "?"), /Unknown/);
  for (const options of [{time: "0"}, {knownAt: NaN}, {maxHops: -1}, {maxHops: 1.5}]) {
    assert.throws(() => shortest("a", "a", options), /time|knownAt|maxHops/);
    assert.throws(() => neighbors("a", options), /time|knownAt|maxHops/);
  }
});
