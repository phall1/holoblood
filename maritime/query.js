import { readFileSync } from "node:fs";
try {
  const { data, query } = JSON.parse(readFileSync(0, "utf8"));
  for (const value of [query.time, query.knownAt]) {
    if (value != null)
      requireField(
        Number.isSafeInteger(value) && Math.abs(value) <= 8640000000000,
        "Invalid Unix time",
      );
  }
  const world = buildMaritimeWorld(snapshotAt(data, query.knownAt));
  const { index, edges } = evidenceView(world, query);
  const result = {
    ...world.stats,
    traversable: edges.length,
    query,
    sources: Object.fromEntries(
      Object.entries(world.data).map(
        ([k, { vessels, edges, ports, ...metadata }]) => [k, metadata],
      ),
    ),
  };
  for (const id of [query.from, query.to]) {
    if (id !== null) requireField(world.byId.has(id), `Unknown entity: ${id}`);
  }
  if (query.from) {
    const node = world.byId.get(query.from);
    result.entity = { id: node.id, name: node.name, kind: node.kind };
    result.neighbors = index.neighbors(node.id);
    if (node.kind === "vessel") {
      result.entity.aliases = node.aliases;
      result.entity.breaks = Array.from(node.breaks?.values() ?? []).filter(
        (g) => query.time == null || g.to <= query.time,
      );
      result.entity.location = world.location(node, query.time ?? undefined);
    }
    if (query.to) result.path = index.shortest(node.id, query.to);
  }
  process.stdout.write(JSON.stringify(result));
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
