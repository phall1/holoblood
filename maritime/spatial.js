// Index fixed port coordinates in a 3D k-d tree. Chord length increases
// with great-circle distance, with no seam at the antimeridian or poles.
function createPortIndex(ports) {
  const radiusKm = 6371.0088;
  const radians = Math.PI / 180;

  function point(lon, lat) {
    if (!Number.isFinite(lon) || !Number.isFinite(lat) || Math.abs(lat) > 90) return null;
    if (Math.abs(lat) === 90) return [0, 0, Math.sign(lat)];
    const longitude = lon % 360;
    const lambda = (longitude === -180 ? 180 : longitude) * radians;
    const phi = lat * radians;
    const r = Math.cos(phi);
    return [r * Math.cos(lambda), r * Math.sin(lambda), Math.sin(phi)];
  }

  function build(nodes, axis) {
    if (!nodes.length) return null;
    nodes.sort((a, b) => a.xyz[axis] - b.xyz[axis]);
    const mid = Math.floor(nodes.length / 2);
    const next = (axis + 1) % 3;
    return {
      ...nodes[mid], axis,
      left: build(nodes.slice(0, mid), next),
      right: build(nodes.slice(mid + 1), next)
    };
  }

  const root = build(ports.map((port, order) => {
    const xyz = point(port.lon, port.lat);
    if (!xyz) throw new RangeError(`Invalid port coordinates: ${port.id}`);
    return {port, order, xyz};
  }), 0);

  function nearest(lon, lat, limitKm = Infinity) {
    const q = point(lon, lat);
    if (!q || !(limitKm >= 0)) return null;
    let best = null;
    let distanceKm = limitKm;
    // Arc length bounds chord length from above, including at the cutoff.
    let bound = Math.min(2, limitKm / radiusKm) + 4 * Number.EPSILON;

    function consider(node) {
      const p = node.xyz;
      const chord = Math.hypot(q[0] - p[0], q[1] - p[1], q[2] - p[2]);
      if (chord > bound) return;
      // Half-angle formula stays accurate even near antipodal points.
      const sum = Math.hypot(q[0] + p[0], q[1] + p[1], q[2] + p[2]);
      const km = 2 * radiusKm * Math.atan2(chord, sum);
      if (km > distanceKm) return;
      if (km === distanceKm && best && node.order > best.order) return;
      best = node;
      distanceKm = km;
      bound = chord + 4 * Number.EPSILON;
    }

    function visit(node) {
      if (!node) return;
      const {xyz, axis, left, right} = node;
      const delta = q[axis] - xyz[axis];
      visit(delta < 0 ? left : right);
      if (Math.abs(delta) > bound) return;
      consider(node);
      if (Math.abs(delta) <= bound) visit(delta < 0 ? right : left);
    }

    visit(root);
    return best && {port: best.port, distanceKm};
  }

  return {nearest};
}
