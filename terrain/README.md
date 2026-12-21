# Earth terrain

`rainier.json` is an offline terrain request for Mount Rainier, Washington,
sampled from [Mapzen Terrain Tiles on AWS](https://registry.opendata.aws/terrain-tiles/)
at XYZ 10/165/360. Its 9 × 9 samples range from 555 to 4,051 m. This coarse
sample misses the summit. Run from the repository root with `holo` and `jq`:

```sh
jq '{create:true,steps:[{op:"terrain",input:.}]}' terrain/rainier.json | holo -s rainier run -
```

Use a fresh session for `create:true`; omit `create` for later imports.
The result is one 128-triangle mesh. The import leaves the camera alone;
this patch spans only 0.35° of longitude. `data.terrain` retains the sample
grid, provenance and display scale. Importing the same terrain ID replaces it.

## Fetch another tile

The optional Python adapter uses `uv` with pinned Pillow. Only this step needs
network access; the native operation reads JSON and never fetches URLs.

```sh
uv run --script terrain/terrarium.py 10 165 360 --cells 8 > fetched.json
cmp terrain/rainier.json fetched.json
uv run --no-project --with pillow==12.2.0 python -B terrain/test_terrarium.py
```

Arguments are zoom (0–15), column, row in XYZ order from the northwest.
`--cells` is 4, 8, 16, 32 (default), 64 or 128 per axis. The public bucket
can change; keep the JSON for exact replay. A fetch reads up to four PNGs,
including neighbors for shared edges. The adapter decodes Terrarium metres
as `256*R + G + B/256 - 32768`. Transparent pixels and the out-of-range
black code become null. Download errors abort the request.

Vertices sit at exact tile boundaries and subdivisions in Web Mercator,
converted to geographic degrees by inverse projection. Nearest pixel-center
ties go southeast, wrapping at the dateline and clamping at the southern
limit. Use the same zoom, cell count, source vintage and exaggeration on
adjacent tiles. There is no stitching across levels of detail.

## Native input and limits

Supply `id`, nonblank `source`, `datum` (vertical reference), `status`
(`observed`, `inferred`, `simulated` or `predicted`), `lon`, `lat` and
`heights_m`. Optional fields are `attribution` and `exaggeration` (default 1,
positive through 100). Each axis has 2–129 vertices. Longitudes increase
west to east within ±180°, with steps below 180°. Split crossings at ±180°
and repeat shared samples. Latitudes decrease north to south, excluding
the poles. Each latitude has one row with one signed elevation per longitude
(-12,000 through 10,000 m). Null omits every touching cell. At least one
complete cell must remain.

The unit sphere has +Y north, +X at 90°E and +Z at Greenwich on the equator.
Radius is `1 + exaggeration * heights_m / 6371000`. No ellipsoid or datum
correction is applied. Mesh positions use f32; small height differences
can round away. AWS output is marked `inferred` because the DEM combines
sources and is resampled. Vertical datum is unverified. Unsuitable for
navigation or surveying.

## Credit and reuse

Rainier: SRTM and GMTED2010 data courtesy of the U.S. Geological Survey,
distributed through Mapzen Terrain Tiles on AWS, resampled here by nearest
neighbor. Keep [the provider credits](ATTRIBUTION.txt) with redistributed
data and display applicable credits alongside renders. They are embedded in
the request; the mesh renderer does not draw attribution. Check the
[source-specific licenses](https://github.com/tilezen/joerd/blob/master/docs/data-sources.md)
and [attribution requirements](https://github.com/tilezen/joerd/blob/master/docs/attribution.md)
for each region before reuse.
