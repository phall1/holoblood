# Local landscape alignment

Use authorized, undistorted landscape imagery with known map references. `skyline`
compares a finite list of supplied views. `pose` solves camera position and
orientation from manually identified landmarks and known calibration. Neither
command searches for arbitrary image locations, reads GPS tags or uploads data.

## Replay from the repository root

```sh
cd geovision
uv run --locked python -m unittest -v
uv run --locked sample.py out/example
uv run --locked geo.py skyline out/example/view.png out/example/views.json \
  --terrain ../terrain/rainier.json --out out/example/sky
uv run --locked geo.py pose out/example/targets.png out/example/controls.json \
  --out out/example/pose
```

Python 3.12.14 and dependencies are pinned. After uv setup the examples work
offline. Use fresh output directories. Each run prints JSON and writes
`report.json` and `preview.png`. Exit 0 accepts the supplied comparison, 1
indicates uncertainty or failed validation (inspect the report), and 2 signals
an input or processing error. Previews contain the input image; keep them local.

The example generates a synthetic silhouette from the real 9×9 Rainier grid,
using the same terrain projection as the matcher. White dots are virtual map
targets projected independently and rounded to whole pixels; visibility of
those targets is simulated. The north-facing camera at ENU `[0,0,1800]` was
recovered within 10 m, with 0.38 px fit and 0.55 px holdout reprojection RMSE.
This checks geometry and plumbing. Real pose accuracy requires surveyed points.

## Supply your own JSON

Start with `views.json` or `controls.json` generated above. Both require
`size: [width,height]` (at least 32 each) and positive `tolerance_px`. Use raw
raster coordinates, origin top left, x right and y down. EXIF rotation is
ignored. Update calibration after resizing or cropping. Coordinates use
`[longitude_deg,latitude_deg,height_m]` with a consistent vertical datum,
on the repository's 6,371 km sphere.

* **Skyline:** `references` lists unique `id`, `station`, `angles_deg`
  `[heading clockwise from north, pitch up]` and `intrinsics` `[f,cx,cy]`
  in pixels. Assume zero roll and square pixels. Use a complete, finite
  [terrain grid](../terrain/README.md) covering the ridges; the projection
  takes the upper envelope of triangle edges without vertical exaggeration.
  References missing any image column are excluded. Crop away trees, overlays
  and foreground obstacles. The green line traces a smooth color edge biased
  toward the sky; magenta shows the leading terrain profile. The gray divider
  marks the independently traced final quarter, withheld from ranking.
  Both sections must meet the mean absolute vertical error tolerance and
  have ≥60% of columns with color contrast ≥15 (two-row RGB distance after
  smoothing). Nearly flat traces (standard deviation below 2 px) fail.
  A single usable reference or another within half the tolerance of the best
  fit score is ambiguous. These are heuristic checks; inspect `near_ties`
  and the overlay. Clouds, missing terrain and similar ridges can fool them.
* **Pose:** `origin` defines the local east/north/up frame. Supply
  `intrinsics: [fx,fy,cx,cy]` in pixels, zero distortion and skew, and rows
  `[longitude_deg,latitude_deg,height_m,x_px,y_px]` under `fit` (≥6) and
  `holdout` (≥2). Choose distinct points spread across the frame and in depth.
  The solver checks geometry, uses SQPnP and Levenberg–Marquardt refinement
  on fit points only, and requires positive depth and every reprojection error
  within tolerance. Circles show measured fit (green) and holdout (orange)
  pixels; magenta crosses show reprojections. `center_enu_m` and
  `enu_to_camera` give `camera = R @ (enu - center)` with camera axes right,
  down, forward. The solver trusts the correspondence labels; inspect them
  visually. Low pixel errors alone cannot prove an absolute location.

## Optional real-image check

From `geovision/`, fetch the [National Park Service Paradise webcam
composite](https://www.nps.gov/mora/learn/photosmultimedia/webcams.htm)
and a denser sample of the same public terrain tile:

```sh
mkdir -p out
curl -fsSL https://www.nps.gov/mora/learn/photosmultimedia/images/webcamMTN_1med_1.jpg -o out/nps.jpg
uv run --locked sample.py out/public out/nps.jpg
uv run --python 3.12.14 --script ../terrain/terrarium.py 10 165 360 --cells 128 > out/dem.json
uv run --locked geo.py skyline out/public/crop.png out/public/paradise.json \
  --terrain out/dem.json --out out/public/check
```

Expected **ambiguous** (exit 1). The sample verifies the photo SHA-256 and
crops the unobstructed 86×65 region at (80,0). Approximate Paradise station,
pitch and focal length were chosen by inspecting the scene. At 349° the fit
and holdout errors were 1.58 and 1.97 px; at 348° they were 2.16 and 0.55 px.
Both headings are plausible. This is an exploratory example, with no surveyed
camera calibration or independent ground truth. Public downloads may change.

Image credit: NPS Webcam Photos, Mount Rainier National Park. Terrain:
USGS SRTM and GMTED2010 via Mapzen Terrain Tiles on AWS. Keep the
[provider credits](../terrain/ATTRIBUTION.txt) with redistributed terrain
and display applicable credits with renders. Unsuitable for navigation.
