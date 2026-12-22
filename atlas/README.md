# HoloRune Atlas

Run from the repository root with Node 22+ and a modern WebGL 2 browser:

```sh
npm ci --prefix atlas --ignore-scripts
holo -s baltic run --maritime maritime/data examples/baltic.json
node atlas/serve.js .holorune/baltic.session.json
```

Open the printed loopback URL. Optionally supply a port after the filename.
For a portable snapshot use `holo -s baltic export > world.json` and
`node atlas/serve.js world.json`. The server reads one trusted file once and
serves only the current world and fixed assets under a random URL. Restart
to refresh; Ctrl-C stops it. Keep this URL private. Anyone with local access
and the URL can read the **entire current world**, including hidden entities.
Selections and playback stay in the page. No write API or analytics.

Drag to pan, scroll or pinch to zoom, right-drag to tilt/rotate. Globe backs
out; Locate returns to the selection. Pick a point or search by name, ID,
country, IMO or MMSI. The inspector separates the last fix from current entity
metadata. The clock spans track samples, starting at world time clamped to
that range; playback traverses it in about 24 seconds. Times in [1e9, 1e10]
are displayed as Unix seconds UTC, others as elapsed seconds.

Atlas maps GeoJSON Point nodes and `data.geo=true` positions (+Z at 0°, +X
east, +Y north), excluding hidden, missing and graph-only entities. Static
points remain visible throughout. Tracks use position plus the last local
sample at or before the cursor. Lines connect fixes for orientation, breaking
at `data.breaks`, invalid positions and antimeridian crossings. No inferred
motion, live feed, historical metadata reconstruction or navigation accuracy.
Meshes and density fields aren't rendered as surfaces. See the
[maritime source notes](../maritime/README.md) for Baltic evidence and licenses.

## Maps and privacy

After npm installation the default map works offline. MapLibre GL JS renders
local [Natural Earth](https://www.naturalearthdata.com/) public-domain
1:50m [country polygons](https://github.com/nvkelso/natural-earth-vector/blob/v5.1.2/geojson/ne_50m_admin_0_countries.geojson)
(`countries.json`: geometry only, rounded to four decimals) and cities from
[v5.1.2 populated places](https://github.com/nvkelso/natural-earth-vector/blob/v5.1.2/geojson/ne_10m_populated_places_simple.geojson)
(`places.json`: name, scale rank, longitude, latitude). Generalized shores
can be visibly displaced at high zoom. The city labels use system fonts.

Use only public locations with online layers. Consent lasts until Disconnect
or reload. Providers receive IP and viewport tile coordinates, which may
reveal locations you select. No world JSON, feature labels or search terms
are sent. Disconnect returns to local geography; already requested tiles may
finish loading. If a provider fails, disconnect. No keys, proxying, bulk
downloads or offline tile packs. Public services can change or be unavailable.

* **Streets**: [OpenFreeMap](https://openfreemap.org/) public vector tiles,
  © [OpenMapTiles](https://openmaptiles.org/) and
  [OpenStreetMap contributors](https://www.openstreetmap.org/copyright)
  (ODbL). Custom styling and a subset of features. Zoom beyond z14 enlarges
  available data. 3D uses supplied render heights, which can be estimated;
  coverage varies. Enable over a city and tilt to inspect.
* **Blue Marble**: NASA EOSDIS [GIBS](https://www.earthdata.nasa.gov/eosdis/science-system-description/eosdis-components/gibs),
  Blue Marble Shaded Relief and Bathymetry, static global composite through
  z8. Higher zoom magnifies pixels. No street-resolution or live imagery.
* **Terrain**: [Mapzen Terrarium via AWS](https://registry.opendata.aws/terrain-tiles/)
  through z14, with [source credits](credits.txt). Relief depends on coverage,
  zoom and pitch. Basemap elevations are independent of entity altitudes.

## Verification

```sh
cd atlas
npx playwright install chromium
BALTIC=../.holorune/baltic.session.json npm test
```

This verifies offline rendering, picking, search, playback, layers and
cancelled consent, saving screenshots in `.local/`. Add `PUBLIC_TILES=1`
only to explicitly test the three online providers with the public example.
Plain `npm test` runs the coordinate and timing checks without a session.
