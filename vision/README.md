# Local image comparison

From the repository root:

```sh
uv run --project vision --locked vision/cli.py compare vision/examples/aral/2000.jpg vision/examples/aral/2014.jpg --out .holorune/aral
uv run --project vision --locked vision/cli.py register vision/examples/aral/2000.jpg --id aral --authorized --registry vision/.references
uv run --project vision --locked vision/cli.py match vision/examples/aral/2014.jpg --registry vision/.references
uv run --project vision --locked python -m unittest discover -s vision
```

Use authorized local scene imagery only. The CLI works offline once dependencies
are installed. Use opaque RGB images (32 px minimum per side, up to 12 MP and
64 MiB). All commands reject images with any nonopaque alpha sample at
native depth before conversion to 8-bit BGR. Registration stores features, filename,
dimensions and SHA-256 in a local `.npz` per ID. Use a trusted registry and
protect it like the originals. IDs are unique; no files are overwritten.

JSON on stdout. Exit 0: registered, matched or ok. Exit 1: rejected; see
`reasons`. Exit 2: input or execution error on stderr. Compare requires a new
or empty directory. A rejected comparison writes only `report.json`, with
`change: null` and `products: {}`. The included run lives at `vision/examples/aral/result/`.

`report.json` (schema_version 1) includes status, width, height, sources,
`registration.{inliers,matches,inlier_ratio,median_error_px,overlap_fraction,homography}`
and `change.{strong_pixels,uncertain_pixels,strong_fraction,uncertain_fraction,overlap_pixels}`.
The homography maps after to before; fractions use the range 0–1. All PNGs share
the before frame. `after.png` is aligned; `change.png` overlays strong (red)
and uncertain (amber) differences. `classes.png` is grayscale: 0 unchanged,
1 uncertain, 2 strong, 255 outside. `overlap.png` is white where comparable.
`residual.png` is grayscale, zero outside overlap. `products` maps every PNG
filename (including the `.png` extension, e.g. `classes.png`) to the lowercase
64-character SHA-256 hex digest of its exact encoded file bytes.

## Interpretation

SIFT descriptors pass a 0.78 nearest-neighbor ratio test in both directions.
USAC/MAGSAC estimates a homography at 3 px tolerance. Require 12 distinct
inliers, 45% support, convex hulls spanning 8% of each frame, median error
≤1.5 px, and a plausible orientation-preserving footprint covering ≥25% of
the reference. `match` ranks accepted references first, then by
`ln(1 + inliers) × inlier_ratio × sqrt(coverage_fraction × overlap_fraction)
/ (1 + median_error_px)`. This score measures geometric support; it is not a
probability. Match uses projected overlap. Compare additionally requires
valid interpolation support for at least 25% of the before frame after warping.
It reports that measured fraction and rejects smaller masks before classification.

Residuals are the maximum absolute channel difference after Gaussian smoothing
and median channel offset correction. Within 3 px of the overlap boundary,
the calculation skips smoothing to avoid mixing in padding and allows only
uncertain detections. The low threshold is the median residual
plus three robust standard deviations (1.4826 × median absolute deviation),
at least 18. Strong changes must exceed the higher threshold (at least 45 or
1.7 × low) even against the local 7×7 channel range, cover at least 64
connected pixels, and avoid borders and bright near-neutral cloud candidates.
Other differences at or above the low threshold are uncertain. Review both
images: these are visual signals, not verified land-cover labels or physical
area measurements. Parallax, shadows, clouds, repeated patterns and graphics
can mislead; broad changes may be suppressed by the assumption of a mostly
stable scene.

## Aral Sea reference

NASA Earth Observatory, Terra MODIS, [World of Change: Shrinking Aral Sea](https://science.nasa.gov/earth/earth-observatory/world-of-change/aral-sea/).
Original NASA JPEGs: [25 August 2000](https://assets.science.nasa.gov/dynamicimage/assets/science/esd/eo/woc/images/aral/aralsea_tmo_2000238.jpg?w=720&h=720&fit=clip)
and [19 August 2014](https://assets.science.nasa.gov/dynamicimage/assets/science/esd/eo/woc/images/aral/aralsea_tmo_2014231.jpg?w=720&h=720&fit=clip).
NASA documents the disappearance of the South Aral Sea's eastern lobe in 2014.
The yellow line marks the approximate 1960 shoreline; common annotations can
contribute to alignment. Clouds also differ, particularly in the northwest.
U.S. government imagery, public domain in the United States; credit NASA,
observe [NASA media guidelines](https://www.nasa.gov/nasa-brand-center/images-and-media/),
and imply no endorsement. The derived analysis is ours.
