const nodes = [
  { id: "north", position: [1, 2, -3], active: true },
  { id: "west", position: [0, 0, 0], active: false },
  { id: "south", position: [4, -1, 2], active: true },
];
const visible = nodes.filter(node => node.active);
const bytes = new Uint8Array([255, 256, -1, 0]);
bytes.subarray(1, 3)[0] = 42;
return {
  bytes: Array.from(bytes),
  ids: visible.map(node => node.id),
  totals: [0, 1, 2].map(axis =>
    visible.reduce((sum, node) => sum + node.position[axis], 0)),
  metadata: JSON.parse('{"title":"Δ","selected":null,"ready":true}'),
};
