"""Local, finite-reference landscape alignment."""

import argparse
import json
import sys
from pathlib import Path

import cv2 as cv
import numpy as np


def check(condition, message):
    if not condition:
        raise ValueError(message)


def numbers(value, shape):
    a = np.asarray(value)
    check(
        a.dtype.kind in "iuf" and a.shape == shape and np.isfinite(a).all(),
        f"expected finite numbers of shape {shape}",
    )
    return a.astype(float)


def enu(points, origin):
    """Spherical Earth, local east/north/up, metres relative to origin."""
    lon, lat, height = np.moveaxis(points, -1, 0)
    check(
        np.all(abs(lon) <= 180) and np.all(abs(lat) < 90), "invalid longitude/latitude"
    )
    lon0, lat0, h0 = numbers(origin, (3,))
    check(abs(lon0) <= 180 and abs(lat0) < 90, "invalid origin")
    dl = np.radians(lon - lon0)
    a, b = np.radians(lat), np.radians(lat0)
    r = 6371000 + height
    x = r * np.cos(a) * np.cos(dl)
    z = r * np.sin(a)
    return np.stack(
        [
            r * np.cos(a) * np.sin(dl),
            z * np.cos(b) - x * np.sin(b),
            x * np.cos(b) + z * np.sin(b) - 6371000 - h0,
        ],
        axis=-1,
    )


def terrain_edges(tile):
    x, y = (numbers(tile[k], (len(tile[k]),)) for k in ("lon", "lat"))
    check(
        2 <= len(x) <= 129
        and 2 <= len(y) <= 129
        and np.all(np.diff(x) > 0)
        and np.all(np.diff(y) < 0),
        "invalid terrain axes",
    )
    h = numbers(tile["heights_m"], (len(y), len(x)))
    p = np.dstack((*np.meshgrid(x, y), h))
    # NW-SE diagonal as in the native terrain mesh.
    return np.concatenate(
        [
            np.stack([a.reshape(-1, 3), b.reshape(-1, 3)], axis=1)
            for a, b in [
                (p[1:], p[:-1]),
                (p[:, 1:], p[:, :-1]),
                (p[1:, 1:], p[:-1, :-1]),
            ]
        ]
    )


def envelope(edges, width, focal, cx, cy):
    # Clip edges at 1 m in camera space before perspective division.
    e = edges[edges[:, :, 2].max(axis=1) >= 1].copy()
    i, j = np.where(e[:, :, 2] < 1)
    delta = e[i, 1 - j] - e[i, j]
    e[i, j] += delta * ((1 - e[i, j, 2]) / delta[:, 2])[:, None]
    uv = e[:, :, :2] / e[:, :, 2:] * focal + [cx, cy]
    lo = np.ceil(uv[:, :, 0].min(axis=1)).clip(0, width).astype(int)
    hi = (np.floor(uv[:, :, 0].max(axis=1)) + 1).clip(0, width).astype(int)
    count = hi - lo
    idx = np.repeat(np.arange(len(e)), count)
    col = np.arange(len(idx)) + np.repeat(lo + count - count.cumsum(), count)
    a, b = uv[idx, 0], uv[idx, 1]
    dx = b[:, 0] - a[:, 0]
    t = np.divide(col - a[:, 0], dx, out=np.zeros_like(dx), where=dx != 0)
    row = np.where(
        dx == 0, np.minimum(a[:, 1], b[:, 1]), a[:, 1] + t * (b[:, 1] - a[:, 1])
    )
    result = np.full(width, np.inf)
    np.minimum.at(result, col, row)
    return result


def reference(edges, width, camera):
    yaw, pitch = np.radians(numbers(camera["angles_deg"], (2,)))
    f, cx, cy = numbers(camera["intrinsics"], (3,))
    check(f > 0 and abs(pitch) < np.pi / 2, "invalid camera")
    right = np.array([np.cos(yaw), -np.sin(yaw), 0])
    forward = np.array(
        [np.sin(yaw) * np.cos(pitch), np.cos(yaw) * np.cos(pitch), np.sin(pitch)]
    )
    rotation = np.stack([right, np.cross(forward, right), forward])
    return envelope(enu(edges, camera["station"]) @ rotation.T, width, f, cx, cy)


def extract(image):
    """Trace a smooth high-contrast path, preferring the first sky transition."""
    h, w = image.shape[:2]
    blur = cv.GaussianBlur(image, (3, 3), 0).astype(float)
    strength = np.linalg.norm(blur[2:] - blur[:-2], axis=2)
    cost = -np.minimum(strength, 90) + np.arange(h - 2)[:, None] * 35 / h
    previous = np.zeros_like(cost, dtype=int)
    rows = np.arange(h - 2)
    steps = np.arange(-3, 4)
    neighbors = (rows[:, None] + steps).clip(0, h - 3)
    for x in range(1, w):
        scores = cost[neighbors, x - 1] + abs(steps) * 9
        previous[:, x] = neighbors[rows, scores.argmin(axis=1)]
        cost[:, x] += scores.min(axis=1)
    path = np.empty(w, dtype=int)
    path[-1] = cost[:, -1].argmin()
    for x in range(w - 1, 0, -1):
        path[x - 1] = previous[path[x], x]
    return path + 1, strength[path, np.arange(w)]


def skyline(image, config, tile, tolerance):
    h, w = image.shape[:2]
    split = w * 3 // 4
    observed, contrast = (
        np.concatenate(parts)
        for parts in zip(extract(image[:, :split]), extract(image[:, split:]))
    )
    edges = terrain_edges(tile)
    good = contrast >= 15
    coverage = [float(mask.mean()) for mask in (good[:split], good[split:])]
    ranking = []
    profiles = {}
    for camera in config["references"]:
        name = camera["id"]
        check(
            isinstance(name, str) and name and name not in profiles,
            "invalid or duplicate id",
        )
        y = reference(edges, w, camera)
        profiles[name] = y
        if np.any((y < 0) | (y >= h)):
            continue
        error = np.abs(y - observed)
        ranking.append(
            {
                "id": name,
                "fit_mae_px": float(error[:split].mean()),
                "holdout_mae_px": float(error[split:].mean()),
            }
        )
    ranking.sort(key=lambda r: r["fit_mae_px"])
    check(ranking, "no reference covers the whole frame")
    best = ranking[0]
    plausible = [
        r["id"]
        for r in ranking
        if r["fit_mae_px"] <= best["fit_mae_px"] + tolerance / 2
    ]
    y = profiles[best["id"]]
    status = "matched"
    if min(coverage) < 0.6 or np.std(observed) < 2:
        status = "insufficient_signal"
    elif max(best["fit_mae_px"], best["holdout_mae_px"]) > tolerance:
        status = "poor_fit"
    elif len(plausible) > 1 or len(ranking) < 2:
        status = "ambiguous"
    cv.line(image, (split, 0), (split, h - 1), (160, 160, 160))
    for curve, color in [(y, (255, 0, 255)), (observed, (0, 255, 0))]:
        cv.polylines(
            image,
            [np.column_stack((np.arange(w), curve.round())).astype(np.int32)],
            False,
            color,
        )
    return {
        "status": status,
        "ranking": ranking,
        "near_ties": plausible,
        "outside_frame": sorted(set(profiles) - {r["id"] for r in ranking}),
        "holdout_start": split,
        "contrast_coverage": coverage,
        "observed_y": observed.tolist(),
        "reference_y": y.tolist(),
        "terrain_id": tile["id"],
        "source": tile["source"],
    }


def controls(group, origin, w, h, minimum):
    n = len(group)
    check(n >= minimum, f"need at least {minimum} points")
    rows = numbers(group, (n, 5))
    uv = rows[:, 3:].copy()
    check(np.all((uv >= 0) & (uv < [w, h])), "control outside frame")
    return enu(rows[:, :3], origin), uv


def pose(image, config, tolerance):
    h, w = image.shape[:2]
    fx, fy, cx, cy = numbers(config["intrinsics"], (4,))
    # Cropping can move the principal point outside the retained pixels.
    check(min(fx, fy) > 0, "invalid calibration")
    k = np.array([[fx, 0, cx], [0, fy, cy], [0, 0, 1]])
    origin = config["origin"]
    xyz, uv = controls(config["fit"], origin, w, h, 6)
    test, pixels = controls(config["holdout"], origin, w, h, 2)
    for points in (np.vstack([xyz, test]), np.vstack([uv, pixels])):
        check(len(np.unique(points, axis=0)) == len(points), "duplicate controls")
    for points in (xyz, uv):
        s = np.linalg.svd(points - points.mean(axis=0), compute_uv=False)
        check(s[-1] > 0.001 * s[0], "degenerate control geometry")
    ok, r, t = cv.solvePnP(xyz, uv, k, None, flags=cv.SOLVEPNP_SQPNP)
    check(ok, "pose solve failed")
    r, t = cv.solvePnPRefineLM(xyz, uv, k, None, r, t)
    rotation = cv.Rodrigues(r)[0]
    center = (-rotation.T @ t).ravel()
    result = {
        "center_enu_m": center.tolist(),
        "origin": origin,
        "enu_to_camera": rotation.tolist(),
        "status": "validated",
    }
    for key, world, measured, color in [
        ("fit", xyz, uv, (0, 255, 0)),
        ("holdout", test, pixels, (0, 180, 255)),
    ]:
        check(np.all((world - center) @ rotation[2] > 0), "point behind camera")
        projected = cv.projectPoints(world, r, t, k, None)[0].reshape(-1, 2)
        errors = np.linalg.norm(projected - measured, axis=1)
        result[key] = {
            "rmse_px": float(np.sqrt(np.mean(errors**2))),
            "errors_px": errors.tolist(),
            "projected_px": projected.tolist(),
        }
        if errors.max() > tolerance:
            result["status"] = "rejected"
        for a, b in zip(measured, projected):
            p, q = (tuple(v.round().clip(-100000, 100000).astype(int)) for v in (a, b))
            cv.circle(image, p, 5, color, 1)
            cv.line(image, p, q, color)
            cv.drawMarker(image, q, (255, 0, 255), markerSize=6)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["skyline", "pose"])
    parser.add_argument("image", type=Path)
    parser.add_argument("config", type=Path)
    parser.add_argument("--terrain", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    try:
        config = json.loads(args.config.read_text())
        image = cv.imdecode(
            np.frombuffer(args.image.read_bytes(), np.uint8),
            cv.IMREAD_COLOR | cv.IMREAD_IGNORE_ORIENTATION,
        )
        check(image is not None, "cannot decode image")
        h, w = image.shape[:2]
        check(min(h, w) >= 32 and config["size"] == [w, h], "wrong image size")
        tolerance = float(numbers(config["tolerance_px"], ()))
        check(tolerance > 0, "invalid tolerance")
        if args.mode == "skyline":
            check(args.terrain is not None, "skyline requires --terrain")
            result = skyline(
                image, config, json.loads(args.terrain.read_text()), tolerance
            )
        else:
            result = pose(image, config, tolerance)
        result.update(mode=args.mode, size=[w, h], tolerance_px=tolerance)
        text = json.dumps(result, indent=2, allow_nan=False)
        args.out.mkdir(parents=True, exist_ok=False)
        check(cv.imwrite(str(args.out / "preview.png"), image), "preview failed")
        (args.out / "report.json").write_text(text + "\n")
        print(text)
        return 0 if result["status"] in ("matched", "validated") else 1
    except (ValueError, KeyError, TypeError, OSError, cv.error, OverflowError) as exc:
        print(json.dumps({"error": str(exc)}), file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
