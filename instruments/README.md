# Earth instruments

From the repository root, use a new session for each plan (`create:true`).
`uv` resolves Python ≥3.11 and `sgp4==2.25`; add `--offline` after `run`
once cached. Times are Unix UTC seconds.

```sh
uv run instruments/earth.py orbit | holo -s iss run -
holo -s iss render orbit.png --time 1797735807
uv run instruments/earth.py wind | holo -s winds run -
holo -s winds render winds.png --time 1797897600
holo -s winds show
uv run instruments/test_earth.py
```

## Predicted orbit and coverage

The default recomputes ISS positions from [CelesTrak GP](https://celestrak.org/NORAD/documentation/gp-data-formats.php)
elements stored in [the Earth demo](../demo/earth/README.md), retaining its URL
and retrieval time. Use `--norad 48274` for Tiangong. The bundled prediction
runs from 1797735267 to 1797741267 at 60×. For your own download:

```sh
uv run instruments/earth.py orbit stations.json --norad 25544 --elevation 20 | holo -s pass run -
uv run instruments/earth.py orbit satellite.tle --count 120 --step 30 | holo -s short run -
```

Accepts one checksummed TLE pair with optional title or CelesTrak-style
OMM JSON (object or array; Earth/TEME/UTC/SGP4). Selects the first matching
record. Local inputs retain the filename and elements; retrieval time is
unknown. `--start` overrides the demo retrieval time or local element epoch
rounded to seconds. Keep near epoch; errors grow with age and maneuvers.
`--step` accepts 1–60 seconds, `--count` 2–120 samples.

`orbit.<NORAD>` uses the demo's SGP4/WGS72 propagation and rotates TEME by
Greenwich mean sidereal time (UT1 approximated by UTC, no polar motion).
Axes point to 90° E, north and Greenwich; one radius R = 6371 km.
`coverage.<NORAD>` outlines geometric line of sight (LOS) above minimum
elevation e (default 10°, range [0°,90°)). For geocentric distance d the
cap radius in radians is `acos(R cos(e)/d) - e`. The display lifts the
36-segment boundary to 1.005 R. Only sample times are propagated; the
viewer interpolates geometry between keys and holds boundary endpoints
outside the interval. The path's animated highlight is decorative.
No terrain, refraction, sensor pointing, signal strength or service guarantee.

## Observed surface wind

`wind.json` contains 175 [NOAA Aviation Weather Center METAR](https://aviationweather.gov/data/api/)
reports from 24 US airports, retrieved at 1797898275. The six-hour query URL
is in `source`; observations span 1797876720–1797897780. Refresh separately:

```sh
uv run instruments/earth.py refresh > latest.json
uv run instruments/earth.py wind latest.json | holo -s latest run -
```

Each `wind.<ICAO>` mesh retains `data.reports`: station, latitude/longitude
in degrees, `obsTime`, wind **from** true north clockwise (`wdir`) and
sustained speed (`wspd`, knots). Arrows point downwind in the local tangent
plane at 1.008 R. Tail to tip is 0.005 R per knot before perspective.
Playback starts at the latest station start (1797879360 here), at 300×.
Each reading holds until the next report or 90 minutes, whichever comes
first. Calm, variable, missing and stale winds have no arrow. Duplicate
times use the last input row. Stations need two timestamps and at least
one drawable vector. No spatial interpolation or forecasting.
