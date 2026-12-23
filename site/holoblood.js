// The numeric engine's bindings: `init` or `initSync` once, then `new Runtime()`.
// A refused call throws its reason as a string.
let wasm;
const released = new FinalizationRegistry((handle) => wasm.runtime_close(handle));

/** Lends `use` the arguments' bytes as (pointer, length) pairs in WebAssembly memory. */
function lend(texts, use) {
  const lent = [];
  try {
    for (const text of texts) {
      const bytes = new TextEncoder().encode(text);
      const at = reserve(bytes.length);
      lent.push([at, bytes.length]);
      new Uint8Array(wasm.memory.buffer, at, bytes.length).set(bytes);
    }
    return use(...lent.flat());
  } finally {
    for (const [at, size] of lent) wasm.blood_free(at, size || 1);
  }
}

function reserve(size) {
  const at = wasm.blood_alloc(size || 1, 16) >>> 0;
  if (!at) throw new RangeError("Out of WebAssembly memory");
  return at;
}

function copyOut(size, fill, read) {
  const at = reserve(size);
  try {
    fill(at);
    return read(wasm.memory.buffer, at);
  } finally {
    wasm.blood_free(at, size || 1);
  }
}

export class Runtime {
  #handle = wasm.runtime_open();
  constructor() {
    if (!this.#handle) throw new Error("Too many runtimes are open at once");
    released.register(this, this.#handle, this);
  }
  free() {
    if (!this.#handle) return;
    released.unregister(this);
    wasm.runtime_close(this.#handle);
    this.#handle = 0n;
  }
  /** Text the last call left, or its refusal. */
  #reply(answer) {
    const size = answer < 0 ? ~answer : answer;
    const text = copyOut(
      size,
      (at) => wasm.runtime_reply(this.#handle, at, size),
      (memory, at) => new TextDecoder("utf-8", { ignoreBOM: true }).decode(new Uint8Array(memory, at, size)),
    );
    if (answer < 0) throw text;
    return text;
  }
  #open() {
    if (!this.#handle) throw new Error("This runtime was freed");
    return this.#handle;
  }
  load(source) {
    return this.#reply(lend([source], (at, size) => wasm.runtime_load(this.#open(), at, size)));
  }
  program() {
    return this.#reply(wasm.runtime_program(this.#open()));
  }
  checkpoint() {
    return this.#reply(wasm.runtime_checkpoint(this.#open()));
  }
  patch(edit) {
    return this.#reply(lend([edit], (at, size) => wasm.runtime_patch(this.#open(), at, size)));
  }
  inspect() {
    return this.#reply(wasm.runtime_inspect(this.#open()));
  }
  sample(time, inputs, advance) {
    this.#reply(lend([inputs], (at, size) => wasm.runtime_sample(this.#open(), time, at, size, advance ? 1 : 0)));
  }
  /** One output of the last sample as a Float64Array; it can be taken once. */
  take(name) {
    const count = lend([name], (at, size) => wasm.runtime_take(this.#open(), at, size));
    if (count < 0) this.#reply(count);
    return copyOut(
      count * 8,
      (at) => wasm.runtime_values(this.#handle, at, count),
      (memory, at) => new Float64Array(memory, at, count).slice(),
    );
  }
}

function start(instance) {
  instance.exports.__wasm_call_ctors?.();
  wasm = instance.exports;
  return wasm;
}

/** Starts from `{ module }`: a WebAssembly.Module or its bytes. */
export function initSync({ module }) {
  if (wasm) return wasm;
  const compiled = module instanceof WebAssembly.Module ? module : new WebAssembly.Module(module);
  return start(new WebAssembly.Instance(compiled, {}));
}

async function open(source) {
  if (source instanceof WebAssembly.Module) return WebAssembly.instantiate(source, {});
  if (typeof source === "string" || source instanceof URL || source instanceof Request) source = fetch(source);
  source = await source;
  if (!(source instanceof Response)) return (await WebAssembly.instantiate(source, {})).instance;
  if (!source.ok) throw new Error(`failed to fetch Wasm: ${source.status} ${source.statusText} fetching '${source.url}'`);
  return (await WebAssembly.instantiate(await source.arrayBuffer(), {})).instance;
}

let opening;
/** Starts from `{ module_or_path }`, by default `holoblood_bg.wasm` beside this file. */
export default function init(options = {}) {
  if (wasm) return Promise.resolve(wasm);
  opening ??= open(options.module_or_path ?? new URL("holoblood_bg.wasm", import.meta.url)).then(start);
  opening.catch(() => (opening = undefined));
  return opening;
}
