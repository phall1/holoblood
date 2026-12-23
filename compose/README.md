# Compose an offline interactive scene

Run from the repository root with a current `holo` build:

```sh
holo describe compose
holo compose demo/seismic.compose.json --data demo/seismic.rows.json -o seismic.html
holo compose demo/harmonics.compose.json -o harmonics.html
```

Open `seismic.html` directly. Search for `us7000u7ci`, select the result,
clear search, then switch to Section and Timeline. The inspector keeps the same
USGS event, even when you scrub back before it occurred. Drag to orbit, scroll
to zoom. Focus centers the selected epicenter. Day coils maps each 24 hours
to one turn with radius proportional to magnitude. The 928 records are a frozen
14-day extract of the [USGS M2.5+ feed](https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/2.5_month.geojson)
ending 2026-12-20 03:35:32 UTC. The page reports the source and cutoff.

Hover over a mark to preview it or select it to inspect the row. With the
plot focused, use the arrow keys to rotate and the **−** and **+** buttons
to zoom. **Compare** pins the current row; select another to compare fields
side by side across views. A square marks the pinned row and a circle marks
the selection. When the recipe includes links, the inspector lists matching
neighbors. **Reduce overlap** keeps one mark per 12-pixel cell plus the
selection and pin, leaving the record count and filters unchanged.

## Authoring

Start with the `example` in `holo describe compose`. Use inline `rows` or pass
a JSON array with `--data`. Either input can be `-` for stdin. `source` is
displayed verbatim. Include provenance, units and the meaning of color and size.
**Every field ships with the page**, including fields unused by the views.

- Provide 1–16,384 flat records, `id` and `label` naming string fields.
  IDs must be unique. `links` connects pairs of IDs. For a mathematical
  domain use `count` instead of `rows`, `id` and `label`: sample IDs are
  `Sample 0`, `Sample 1`, … with numeric fields `index` and `u` (0–1).
- Optional `metric` sets the minimum-value slider and scales marker size and
  color across the full dataset. `clock` progressively reveals records up to
  the current value. Both name numeric fields.
- Give each of 1–8 views a unique `name` and either `globe` (longitude and
  latitude field names in degrees) or `xyz` (three expressions). Aim for
  coordinates near ±1. `axes` labels positive X, Y, Z. Override `radius`
  (1–14 pixels) or `tone` (0 green, 0.5 slate, 1 copper) with expressions.
- Expressions are numbers, numeric field names, `["unit","field"]` (min/max
  scaled to ±1, constant maps to zero), or prefix operations from
  `holo describe artifact`, e.g. `["sin",["mul",["time"],6.2831853]]`.
  Time runs from 0 to 1. Each compiled view must fit the portable engine limits.

Omit `-o` to validate. Native execution samples 0, 0.5 and 1 and reports the
last frame's ranges. The browser checks intermediate frames during playback.
MCP `compose` accepts `{recipe, html?: boolean}` with inline records (1 MiB
request limit). Set `html` to receive the page as an embedded resource.

**Recipe** downloads the complete input with samples expanded; **View .holo**
downloads the active numeric program for `holo eval` or further edits.
**Save PNG** captures the canvas. Rendering uses Canvas2D and the bundled
HoloBlood WebAssembly runtime. No server, CDN, or API key is required.

To test both exports with `playwright-core` and Chromium installed, run
`node compose/check.cjs seismic.html harmonics.html`. Set `CHROMIUM` to
override the browser executable.
