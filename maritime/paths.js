// Treat the graph as immutable after indexing. Input order breaks shortest-path ties.
function createPathIndex(nodes, edges) {
  const incident = new Map();
  for (const {id} of nodes) {
    if (typeof id !== "string") throw new TypeError("Expected a string node id");
    if (incident.has(id)) throw new Error(`Duplicate node id: ${id}`);
    incident.set(id, []);
  }

  function adjacency(id) {
    const list = incident.get(id);
    if (!list) throw new Error(`Unknown node: ${id}`);
    return list;
  }

  function checkTime(name, value) {
    if (value !== undefined && !Number.isFinite(value)) {
      throw new TypeError(`${name} must be finite epoch seconds`);
    }
  }

  for (const edge of edges) {
    const {from, to, since, until, observed} = edge;
    checkTime("since", since);
    checkTime("until", until);
    checkTime("observed", observed);
    if (since >= until) throw new RangeError("since must precede until");
    adjacency(from).push(edge);
    if (from !== to) adjacency(to).push(edge);
  }

  function query({time, knownAt, excludeSources, directed = false, maxHops} = {}) {
    checkTime("time", time);
    checkTime("knownAt", knownAt);
    if (maxHops !== undefined && (!Number.isSafeInteger(maxHops) || maxHops < 0)) {
      throw new RangeError("maxHops must be a nonnegative integer");
    }
    const excluded = new Set(excludeSources);
    function allows(id, edge) {
      if (directed && edge.from !== id) return false;
      // Omitted bounds and query times are undefined, so comparisons are false.
      if (time < edge.since || time >= edge.until) return false;
      if (edge.observed > knownAt) return false;
      return !excluded.has(edge.source);
    }
    return {allows, limit: maxHops ?? Infinity};
  }

  function neighbors(id, options) {
    const list = adjacency(id);
    const {allows, limit} = query(options);
    return limit === 0 ? [] : list.filter(edge => allows(id, edge));
  }

  function other(id, edge) {
    return edge.from === id ? edge.to : edge.from;
  }

  function reconstruct(previous, id) {
    const ids = [id], path = [];
    while (previous.get(id)) {
      const edge = previous.get(id);
      path.push(edge);
      id = other(id, edge);
      ids.push(id);
    }
    return {ids: ids.reverse(), edges: path.reverse()};
  }

  function shortest(from, to, options) {
    adjacency(from);
    adjacency(to);
    const {allows, limit} = query(options);
    if (from === to) return {ids: [from], edges: []};

    const previous = new Map([[from, null]]);
    const queue = [from];
    let head = 0;
    for (let depth = 0; head < queue.length && depth < limit; depth++) {
      const end = queue.length;
      while (head < end) {
        const id = queue[head++];
        for (const edge of incident.get(id)) {
          const next = other(id, edge);
          if (previous.has(next) || !allows(id, edge)) continue;
          previous.set(next, edge);
          if (next === to) return reconstruct(previous, to);
          queue.push(next);
        }
      }
    }
    return null;
  }

  return {shortest, neighbors};
}
