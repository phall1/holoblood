function createEvidenceGraph(container, onPick) {
  const root = document.createElement('div');
  root.className = 'ev-net';
  root.setAttribute('role', 'group');
  root.setAttribute('aria-label', 'Evidence network');
  root.innerHTML = `<style>
    .ev-net {width:100%;height:100%;overflow:auto;background:var(--ink);color:var(--paper);
      font:13px/1.2 system-ui,sans-serif;isolation:isolate}
    .ev-net * {box-sizing:border-box}
    .ev-net .plot {position:relative;overflow:hidden;min-width:220px;min-height:240px;height:100%}
    .ev-net svg {position:absolute;inset:0;width:100%;height:100%;pointer-events:none}
    .ev-net button {appearance:none;position:absolute;margin:0;padding:0;cursor:pointer;
      font:inherit;letter-spacing:normal;text-transform:none;color:inherit;
      border:1px solid #525856;border-radius:8px;background:var(--panel)}
    .ev-net .entity {display:flex;align-items:center;gap:9px;padding:0 10px;text-align:left;
      height:56px;--mark:var(--sea)}
    .ev-net .listed {--mark:var(--paper)}
    .ev-net .active {--mark:var(--gold);border-color:var(--mark);background:#352d28}
    .ev-net .mark {flex:none;width:10px;height:10px;border-radius:50%;
      background:var(--mark)}
    .ev-net .listed .mark {border-radius:1px;transform:rotate(45deg)}
    .ev-net .copy {min-width:0}
    .ev-net small,.ev-net .link,.ev-net footer {font:11px/15px ui-monospace,monospace}
    .ev-net small {display:block;color:var(--mark);font-size:10px;white-space:nowrap}
    .ev-net strong {display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:2;
      overflow:hidden;overflow-wrap:anywhere;font:600 13px/15px system-ui;color:var(--paper)}
    .ev-net .link {position:absolute;text-align:center;color:var(--sea);background:var(--ink);
      overflow:hidden;text-overflow:ellipsis;white-space:nowrap;line-height:18px}
    .ev-net .route {color:var(--gold)}
    .ev-net footer {position:absolute;bottom:0;left:0;right:0;height:40px;padding:0 10px;
      display:flex;align-items:center;gap:4px;background:var(--panel);border-top:1px solid var(--line);
      color:var(--soft)}
    .ev-net footer button {position:static;width:32px;height:32px;font-size:18px}
    .ev-net footer span {flex:1}
    .ev-net button:disabled {opacity:.35;cursor:default}
    .ev-net button:enabled:hover,.ev-net button:focus-visible {border-color:var(--sea);background:#333936}
    .ev-net button:focus-visible {outline:2px solid #fff;outline-offset:2px}
  </style><div class="plot"></div>`;
  container.replaceChildren(root);
  const plot = root.lastElementChild;
  let focus, links = [], route = [], page = 0, previousKey;

  function draw({ nodes, edges, selected, path = [] }) {
    const byId = new Map(nodes.map(n => [n.id, n]));
    focus = byId.get(selected);
    route = path.map(id => byId.get(id));
    if (route.length < 2 || route.includes(undefined)) route = [];
    const key = JSON.stringify([selected, path]);
    if (key !== previousKey) page = 0;
    previousKey = key;
    links = route.length ? pathLinks(edges) : neighbors(edges, byId);
    render();
  }

  function neighbors(edges, byId) {
    const result = [];
    for (const edge of edges) {
      if (edge.from !== focus?.id && edge.to !== focus?.id) continue;
      const forward = edge.from === focus.id;
      const node = byId.get(forward ? edge.to : edge.from);
      if (node) result.push({ node, edge, forward });
    }
    return result;
  }

  function pathLinks(edges) {
    // Match createPathIndex's input-order tie break, including reverse traversals.
    const index = new Map();
    for (const node of route) index.set(node.id, new Map());
    function remember(from, to, edge) {
      const row = index.get(from);
      if (row && !row.has(to)) row.set(to, edge);
    }
    for (const edge of edges) {
      remember(edge.from, edge.to, edge);
      remember(edge.to, edge.from, edge);
    }
    return route.slice(1).map((node, i) => {
      const from = route[i].id;
      const edge = index.get(from).get(node.id);
      return { node, edge, forward: edge?.from === from };
    });
  }

  function position(el, x, y, width) {
    Object.assign(el.style, { left: `${x}px`, top: `${y}px`, width: `${width}px` });
    plot.append(el);
  }

  function card(node, x, y, width) {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'entity';
    button.classList.toggle('listed', node.listed);
    if (node.id === focus?.id) {
      button.classList.add('active');
      button.setAttribute('aria-current', 'true');
    }
    button.innerHTML = '<span class="mark"></span><span class="copy"><small></small><strong></strong></span>';
    const kind = node.kind.toUpperCase() + (node.listed ? ' · LISTED' : '');
    button.querySelector('small').textContent = kind;
    button.querySelector('strong').textContent = node.name;
    button.title = `${node.name} · ${kind}`;
    button.onclick = () => {
      const keyboard = button.matches(':focus-visible');
      onPick(node.id);
      if (keyboard && !button.isConnected) plot.querySelector('.active')?.focus();
    };
    position(button, x, y - 28, width);
  }

  function line(d, highlighted = false) {
    const stroke = document.createElementNS('http://www.w3.org/2000/svg', 'path');
    stroke.setAttribute('d', d);
    stroke.setAttribute('stroke', highlighted ? 'var(--gold)' : 'var(--sea)');
    stroke.setAttribute('stroke-width', '1.5');
    plot.firstElementChild.append(stroke);
  }

  function label({ edge, forward, node }, parent, x, y, width, side) {
    const tag = document.createElement('span');
    tag.className = route.length ? 'link route' : 'link';
    const arrows = ['←→', '↓↑', '→←'][side + 1];
    const relation = edge?.relation || 'Unverified link';
    tag.textContent = `${edge ? arrows[forward ? 0 : 1] : '?'} ${relation}`;
    const [from, to] = forward ? [parent, node] : [node, parent];
    tag.title = `${from.name} → ${relation} → ${to.name}\n${edge?.reference || ''}`;
    position(tag, x, y, width);
  }

  function branches(items, w, h, columns) {
    const width = Math.min(238, Math.floor((w - 20) / (columns + 1) * .82));
    const hub = columns === 2 ? (w - width) / 2 : 10;
    card(focus, hub, h / 2, width);
    items.forEach((item, i) => {
      const left = columns === 2 && i % 2 === 0;
      const count = Math.ceil((items.length - i % columns) / columns);
      const step = Math.min(128, h / count);
      const y = h / 2 + (Math.floor(i / columns) - (count - 1) / 2) * step + 9;
      const x = left ? 10 : w - width - 10;
      const start = left ? hub : hub + width;
      const end = left ? x + width : x;
      const mid = (start + end) / 2;
      line(`M${start},${h / 2} C${mid},${h / 2} ${mid},${y} ${end},${y}`);
      label(item, focus, x, y - 48, width, left ? -1 : 1);
      card(item.node, x, y, width);
    });
  }

  function stack(items, start, w, h) {
    const chain = route.length > 0;
    const width = Math.min(w - 42, 320);
    const x = (w - width) / 2;
    const step = Math.min(112, (h - 72) / items.length);
    const top = (h - step * items.length) / 2;
    card(chain ? route[start] : focus, x, top, width);
    items.forEach((item, i) => {
      const y = top + step * (i + 1);
      if (chain) line(`M${w / 2},${y - step} V${y}`, !!item.edge);
      else line(`M${x},${top} h-13 V${y} h13`);
      const parent = chain ? route[start + i] : focus;
      label(item, parent, x + 4, y - step / 2 - 9, width - 8, 0);
      card(item.node, x, y, width);
    });
  }

  function footer(start, end, last) {
    const bar = document.createElement('footer');
    const summary = document.createElement('span');
    summary.setAttribute('role', 'status');
    const noun = route.length ? 'steps' : 'links';
    summary.textContent = links.length ? `${start + 1}–${end} / ${links.length} ${noun}` : 'No connections';
    bar.append(summary);
    if (last) {
      for (const direction of [-1, 1]) {
        const button = document.createElement('button');
        button.type = 'button';
        button.disabled = page + direction < 0 || page + direction > last;
        button.textContent = direction < 0 ? '‹' : '›';
        button.setAttribute('aria-label', direction < 0 ? 'Previous page' : 'Next page');
        button.onclick = () => {
          page += direction;
          render();
          const controls = plot.querySelectorAll('footer button');
          const target = controls[direction > 0 ? 1 : 0];
          (target.disabled ? plot.querySelector('footer button:enabled') : target).focus();
        };
        bar.append(button);
      }
    }
    plot.append(bar);
  }

  function layout(w, h) {
    const columns = w >= 650 && links.length > 1 ? 2 : 1;
    const vertical = route.length > 0 || w < 434;
    const capacity = vertical ? Math.min(6, Math.floor((h - 72) / 84))
      : columns * Math.min(6, Math.floor(h / 90));
    return { columns, vertical, capacity };
  }

  function render() {
    const w = plot.clientWidth, h = plot.clientHeight - 40;
    if (!w || h <= 0) return;
    const { columns, vertical, capacity } = layout(w, h);
    const last = Math.max(0, Math.ceil(links.length / capacity) - 1);
    page = Math.min(page, last);
    const start = page * capacity;
    const items = links.slice(start, start + capacity);
    plot.innerHTML = '<svg aria-hidden="true" fill="none"></svg>';
    if (items.length && vertical) stack(items, start, w, h);
    else if (items.length) branches(items, w, h, columns);
    else if (focus) {
      const width = Math.min(w - 24, 238);
      card(focus, (w - width) / 2, h / 2, width);
    }
    footer(start, start + items.length, last);
  }

  new ResizeObserver(render).observe(plot);
  return { draw };
}
