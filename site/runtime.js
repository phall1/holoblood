import init, { Runtime } from "./holoblood.js";

let ready;
function encode(value) {
  return JSON.stringify(value, (_, x) => {
    if (typeof x !== "number") return x;
    if (!Number.isFinite(x)) throw new RangeError("Expected finite numbers");
    if (!Object.is(x, -0)) return x;
    if (!JSON.rawJSON) throw new RangeError("Signed zero requires JSON.rawJSON");
    return JSON.rawJSON("-0.0");
  });
}
export async function createRuntime() {
  await (ready ??= init());
  const engine = new Runtime();
  let names = [];
  function sample(time, inputs, advance) {
    engine.sample(time, encode(inputs), advance);
    return Object.fromEntries(names.map(name => [name, engine.take(name)]));
  }
  return {
    load(program) {
      const receipt = JSON.parse(engine.load(typeof program === "string" ? program : encode(program)));
      names = Object.keys(JSON.parse(engine.program()).outputs);
      return receipt;
    },
    frame: (time, inputs = {}) => sample(time, inputs, false),
    step: (time, inputs = {}) => sample(time, inputs, true),
    inspect: () => JSON.parse(engine.inspect()),
    patch: edit => JSON.parse(engine.patch(encode(edit))),
    checkpoint: () => JSON.parse(engine.checkpoint()),
    exportProgram: () => JSON.parse(engine.program()),
    exportText: () => engine.program(),
    dispose: () => engine.free()
  };
}
