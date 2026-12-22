# Calibrated stereo

Run from the repository root with [uv](https://docs.astral.sh/uv/). The optional
scripts pin Python 3.12.14, NumPy and headless OpenCV. No dataset is bundled.

```sh
uv run --script reconstruction/stereo.py --download adirondack
holo -s adirondack import adirondack/world.json
holo -s adirondack show
```

Choose a **new** output directory and session. For the color view, open
[`viewer.html`](viewer.html) directly in a WebGL 2 browser and drop
`adirondack/surface.ply` onto it. Switch between the surface and its RGB point
cloud. Drag or use arrows to orbit, Shift-drag to pan, scroll or use +/− to
zoom. The viewer reads files locally and makes no network requests.

It also accepts local `.splat` files up to 64 MiB: 32 bytes per Gaussian,
little-endian float32 XYZ and linear scales, byte RGBA, then byte quaternion
WXYZ centered at 128. It projects anisotropic Gaussians orthographically,
sorts by center depth in bins and composites back to front. Large outliers
affect framing. This preview uses stored color, without view-dependent lighting.
Training and arbitrary PLY formats are outside its scope.

## Inputs and evidence

`--download` retrieves [Adirondack-perfect.zip](https://vision.middlebury.edu/stereo/data/scenes2014/zip/Adirondack-perfect.zip)
(~98 MiB, verified SHA-256 in `stereo.py`). For offline reuse, download that
file once and substitute `--archive Adirondack-perfect.zip` for `--download`.
Source: [Middlebury 2014 stereo datasets](https://vision.middlebury.edu/stereo/data/scenes2014/),
D. Scharstein et al., *High-Resolution Stereo Datasets with Subpixel-Accurate
Ground Truth*, GCPR 2014. Consult the source for citation and use conditions.

For an authorized, already rectified pair:

```sh
uv run --script reconstruction/stereo.py --pair ./pair --source 'collection:scene-id' result
```

Supply `im0.png` (left), `im1.png` (right) and Middlebury-style `calib.txt`:
`cam0`, `cam1` (square pixels, identical focal lengths and vertical centers),
`doffs` = right minus left principal x, `baseline` in mm, `width`, `height`,
`ndisp` for a nonnegative disparity search and `dymax=0`. Use trusted local
images. The source string is your assertion; hashes identify the actual inputs.
This path has no reference-based evaluation.

## Interpreting a run

- `report.json` records input hashes, source, calibration, working intrinsics,
  method and counts. The long side is capped at 720 pixels. At each accepted
  pixel, depth is `fx * baseline_m / (disparity_px + doffs)` using scaled values.
  Positions are inferred metres relative to the left camera, X right, Y up,
  Z toward the viewer. Calibration and correspondence errors affect scale.
- `maps.npz` holds raw left `disparity_px` (−1 invalid), nearest-sampled
  left/right disagreement `lr_px`, absolute warped grayscale error `residual_gray`,
  heuristic `confidence` and Boolean `mask`. Reject invalid matches and
  nonpositive denominators; require disagreement ≤1 px, residual ≤24/255 and
  `exp(−lr_px − residual_gray/24)` ≥0.25. Confidence is a consistency score,
  not a probability. PNG previews show disparity relative to search width,
  residual clipped at 48 gray levels, confidence and the accepted mask.
- `surface.ply` stores all accepted colored vertices in row order plus indexed
  triangles. `world.json` embeds the report and a monochrome HoloRune mesh
  sampled every third pixel. Both require all pixels in each patch to pass,
  with maximum depth ≤1.04 times minimum. Gaps are intentional; only the
  jointly visible surface is estimated. Reflections, repetitive texture and
  occlusions can still produce wrong geometry.

## Real-data regression

```sh
uv run --script reconstruction/check.py  # or append a local Adirondack-perfect.zip
```

`disp0.pfm` is used only after reconstruction. Compare accepted pixels with
finite nearest-sampled reference disparities scaled to working pixels.
Coverage uses all finite reference pixels as denominator; `bad_2px` is the
fraction of compared pixels with absolute error above two working pixels.
On the 720 × 497 run: 258,222 accepted vertices, 496,036 dense triangles,
50,842 world triangles, 72.23% reference coverage, median absolute disparity
error 0.259 px and 4.77% above two pixels. These are single-scene diagnostics,
not an official benchmark score or a depth accuracy guarantee.
