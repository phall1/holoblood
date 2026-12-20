Run either snapshot offline in a fresh session, or run both in this order
to center the camera on the ISS:

```sh
holo --session earth open
holo --session earth script demo/earth/weather.js
holo --session earth script demo/earth/orbits.js
holo --session earth show
```

`weather.js` shows NOAA Aviation Weather Center METAR air temperatures
(amber ≥20 °C). `observed_at` is each report's `obsTime`. `data.report`
preserves the raw bulletin, including any trend text. Only the reported
temperature is plotted. Weather stays fixed during playback.

`orbits.js` predicts 100 minutes from retrieval at one-minute intervals,
played at 60×. Each track embeds its CelesTrak GP record in `data.elements`;
`EPOCH` is UTC and describes the elements, not a position fix. SGP4 positions
use approximate Earth rotation and a spherical globe. For visualization only.

Both scripts retain the request URL in `source` and the download time in
`data.retrieved_at`. Numeric times are Unix seconds. Refresh with
`uv run demo/earth/refresh.py` (public endpoints, pinned Python sgp4).
Run `uv run --offline demo/earth/refresh.py --check` with the dependency
cached to regenerate in memory and compare with the checked-in scripts.
