// For PsychoScript's upstream `run` example. Keep the parsed tree in the VM.
const array = n => JSON.parse("[".repeat(n) + "]".repeat(n)).length;
const object = n => typeof JSON.parse('{"a":'.repeat(n) + "1" + "}".repeat(n)).a;
const deepest = parse => {
  let lo = 0;
  let hi = 514;
  while (hi - lo > 1) {
    const n = Math.floor((lo + hi) / 2);
    try {
      parse(n);
      lo = n;
    } catch (e) {
      if (e.name !== "RangeError" || e.message !== "Maximum call stack size exceeded") throw e;
      hi = n;
    }
  }
  return lo;
};
return [1].map(() => [deepest(array), deepest(object)])[0];
