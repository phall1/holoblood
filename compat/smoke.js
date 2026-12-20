const nodes = [
  { id: "north", position: [1, 2, -3], active: true },
  { id: "west", position: [0, 0, 0], active: false },
  { id: "south", position: [4, -1, 2], active: true },
];
const visible = nodes.filter(node => node.active);
return {
  ids: visible.map(node => node.id),
  totals: [0, 1, 2].map(axis =>
    visible.reduce((sum, node) => sum + node.position[axis], 0)),
  metadata: JSON.parse('{"title":"Δ","selected":null,"ready":true}'),
};
