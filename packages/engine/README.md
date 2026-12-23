# HoloBlood program version 1

A `.holo` file is UTF-8 JSON. The interpreter accepts numeric operations only.
Programs have no filesystem, network, process, device or wall-clock access.
The caller supplies time in seconds and exactly the required finite scalar inputs.
The application decides what output names mean.

```json
{
  "version": 1,
  "size": 4,
  "nodes": {
    "samples": {"op": "data", "values": [0, 1, 0, -1]},
    "gain": {"op": "input", "name": "level"},
    "signal": {"op": "mul", "args": ["samples", "gain"]}
  },
  "outputs": {"audio": "signal"}
}
```

## Sampling

`const` takes `value`. `input` takes `name`. `time` reads the host clock.
`index` generates 0 through size−1. `u` generates the inclusive interval
[0, 1] (zero for size 1). `data` takes `size` finite values. All other
operations take ordered node IDs in `args`. Run `holo describe artifact`
for the operator catalog and arities. Scalars broadcast when paired with
vectors. An all-scalar result has one element. Angles use radians; `log`
is natural, `mod` follows the divisor's sign, `lt` returns 0 or 1,
`mix(a,b,t)` interpolates, and `select(condition,yes,no)` tests nonzero.
All declared nodes execute, including both arms of `select`. Invalid
numeric results fail the sample without publishing a partial cache or state.

`frame` previews. `step` samples once, returns the pre-update outputs and
commits all scalar state slots together. A `state` node declares `name` and
initial `value`; top-level `next` maps each slot name to the node supplying
its next value. These explicit delays are the only form of feedback.
See [feedback](../../demo/feedback.holo).

## Live agent protocol

`holo live` runs one engine per process. Send one JSON object per line; each
line gets a JSON response. Example:

```jsonl
{"op":"load","revision":0,"program":{"version":1,"size":4,"nodes":{"u":{"op":"u"},"k":{"op":"const","value":2},"y":{"op":"mul","args":["u","k"]}},"outputs":{"y":"y"}}}
{"op":"sample"}
{"op":"inspect"}
{"op":"sample"}
```

The last sample evaluates zero new definitions. `inspect.definitions` maps
local IDs to SHA-256 addresses. To change `k`, send
`{"op":"patch","edit":{"expect":{"k":"<address from inspect>"},"nodes":{"k":{"op":"const","value":3}}}}`.
`expect` must cover every write. Include other definitions whose values
informed the edit. Use `null` for an expected absent name or a deletion.
Independent edits can commit against the same starting graph; a changed
dependency conflicts if its dependent was in the read set. To replace
outputs, bindings or size use `load` with the current program revision.
Revision checks cover structural edits, not simulation steps.

`sample` accepts `inputs`, `time` and `advance` (defaults `{}`, `0`, `false`).
`export` returns the program with original initializers. `checkpoint` substitutes
current slot values so a fresh instance can resume with its own clock and
inputs. Loading either into an existing engine preserves slots by name.
Copying an `Engine` gives an independent branch.

## Identity, limits and portability

Definition addresses incorporate the format domain, operation, constant bits,
data or external binding name, generator size and ordered dependency addresses.
Aliases are local. A slot name is its running identity. A state read includes
its initializer in the definition address; `next` describes the separate
transition. Addresses identify computations, not results or entire histories.
`changed` and `reused` count new graph aliases by structural match; `removed`
counts discarded unique addresses. `inspect.order` lists local IDs in plan
order. `inspect.recomputed` lists IDs whose address was evaluated in the
last successful sample, also in plan order. Multiple IDs may share one
address; `evaluated` counts distinct addresses. A structural change clears
this trace. Failed samples preserve it. A load validates the whole graph; caching
applies to evaluation. Cache entries are local to a live instance and depend
on actual time, slot and input values. Native runs use the system's
transcendental functions and browsers use our own, which can differ in the last bits. There is no global verification cache.

Limits: 1 MiB of source and normalized JSON, 512 nodes, 32 outputs, 128 bytes
per identifier, size 1–1,048,576 and 8,388,608 total vector elements across
nodes and outputs. Hosts may impose narrower transport limits. Browser code
can use `createRuntime` in `site/runtime.js`; `load` accepts source text or
an object. Use `exportText()` for lossless source interchange, including
signed zero. Browser `frame` and `step` return named Float64Arrays.
