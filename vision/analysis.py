"""Local feature registration and conservative visual change screening."""

from dataclasses import dataclass

import cv2 as cv
import numpy as np

MIN_OVERLAP = 0.25


@dataclass
class Features:
    size: tuple[int, int]
    points: np.ndarray
    descriptors: np.ndarray


def extract(image):
    gray = cv.cvtColor(image, cv.COLOR_BGR2GRAY)
    points, descriptors = cv.SIFT_create(
        nfeatures=3500, contrastThreshold=0.025
    ).detectAndCompute(gray, None)
    coords = np.float32([p.pt for p in points]).reshape(-1, 2)
    if descriptors is None:
        descriptors = np.empty((0, 128), np.float32)
    return Features(gray.shape[::-1], coords, descriptors)


def distinctive(a, b):
    pairs = cv.BFMatcher().knnMatch(a.descriptors, b.descriptors, k=2)
    return {m.queryIdx: m.trainIdx for m, n in pairs if m.distance < 0.78 * n.distance}


def correspondences(query, reference):
    if min(len(query.points), len(reference.points)) < 2:
        return [], []
    backward = distinctive(reference, query)
    forward = distinctive(query, reference)
    # SIFT can issue several orientations for one physical point.
    pairs = [(i, j) for i, j in forward.items() if backward.get(j) == i]
    pairs.sort(
        key=lambda ij: np.linalg.norm(
            query.descriptors[ij[0]] - reference.descriptors[ij[1]]
        )
    )
    src, dst = {}, set()
    for i, j in pairs:
        a, b = tuple(query.points[i]), tuple(reference.points[j])
        if a not in src and b not in dst:
            src[a] = b
            dst.add(b)
    return np.float32(list(src)), np.float32(list(src.values()))


def corners(size):
    w, h = size
    return np.float32([[0, 0], [w, 0], [w, h], [0, h]])


def project(points, matrix):
    return cv.perspectiveTransform(points[:, None], matrix)[:, 0]


def footprint(matrix, source, target):
    box = corners(source)
    depths = box @ matrix[2, :2] + matrix[2, 2]
    if not np.isfinite(depths).all() or depths.min() <= 0.25 * depths.max():
        return 0.0
    quad = project(box, matrix)
    if not cv.isContourConvex(quad) or cv.contourArea(quad, oriented=True) <= 0:
        return 0.0
    lengths = np.linalg.norm(np.roll(quad, 1, axis=0) - quad, axis=1)
    scales = lengths / np.array([source[1], source[0]] * 2)
    if scales.max() > scales.min() * 4:
        return 0.0
    area, _ = cv.intersectConvexConvex(quad, corners(target))
    return float(np.clip(area / (target[0] * target[1]), 0, 1))


def coverage(points, size):
    return cv.contourArea(cv.convexHull(points)) / (size[0] * size[1])


def register_pair(query, reference):
    src, dst = correspondences(query, reference)
    diag = {
        "accepted": False,
        "score": 0.0,
        "query_features": len(query.points),
        "reference_features": len(reference.points),
        "matches": len(src),
        "inliers": 0,
        "inlier_ratio": 0.0,
        "median_error_px": None,
        "overlap_fraction": 0.0,
        "homography": None,
        "reasons": [],
    }
    if len(src) < 12:
        diag["reasons"].append("fewer than 12 distinct mutual matches")
        return diag
    matrix, mask = cv.findHomography(
        src, dst, cv.USAC_MAGSAC, 3.0, maxIters=10000, confidence=0.999
    )
    if matrix is None or not np.isfinite(matrix).all() or not mask.any():
        diag["reasons"].append("no robust homography")
        return diag
    keep = mask.ravel().astype(bool)
    a, b = src[keep], dst[keep]
    errors = np.linalg.norm(project(a, matrix) - b, axis=1)
    ratio = len(a) / len(src)
    spread = min(coverage(a, query.size), coverage(b, reference.size))
    overlap = footprint(matrix, query.size, reference.size)
    median = float(np.median(errors))
    diag.update(
        inliers=len(a),
        inlier_ratio=ratio,
        coverage_fraction=spread,
        median_error_px=median,
        p95_error_px=float(np.percentile(errors, 95)),
        overlap_fraction=overlap,
        homography=matrix.tolist(),
    )
    gates = [
        (len(a) >= 12, "fewer than 12 inliers"),
        (ratio >= 0.45, "inlier ratio below 0.45"),
        (spread >= 0.08, "inlier hull covers under 8% of a frame"),
        (median <= 1.5, "median reprojection error above 1.5 px"),
        (overlap >= MIN_OVERLAP, "invalid footprint or under 25% overlap"),
    ]
    diag["reasons"] = [reason for ok, reason in gates if not ok]
    diag["accepted"] = not diag["reasons"]
    diag["score"] = float(
        np.log1p(len(a)) * ratio * np.sqrt(spread * overlap) / (1 + median)
    )
    return diag


def align(before, after, matrix):
    size = before.shape[1::-1]
    aligned = cv.warpPerspective(after, matrix, size)
    valid = cv.warpPerspective(np.full(after.shape[:2], 255, np.uint8), matrix, size)
    return aligned, valid == 255


def cloud_like(image):
    # Bright near-neutral surfaces may also be snow or sun glare.
    low, high = image.min(axis=2), image.max(axis=2)
    return cv.dilate(
        np.uint8((low > 205) & (high - low < 30)), np.ones((11, 11), np.uint8)
    ).astype(bool)


def classify(before, aligned, overlap):
    kernel = np.ones((7, 7), np.uint8)
    interior = cv.erode(
        np.uint8(overlap), kernel, borderType=cv.BORDER_CONSTANT, borderValue=0
    ).astype(bool)
    if not interior.any():
        raise ValueError("no comparable interior")
    a, b = [
        cv.GaussianBlur(im, (7, 7), 1.4).astype(np.float32) for im in (before, aligned)
    ]
    offset = np.median((b - a)[interior], axis=0)
    difference = np.abs(b - offset - a)
    residual = difference.max(axis=2)
    # Near the overlap boundary a blur would mix in invalid warp padding.
    fringe = overlap & ~interior
    residual[fringe] = np.abs(aligned[fringe] - offset - before[fringe]).max(axis=1)
    baseline = np.median(residual[interior])
    mad = np.median(np.abs(residual[interior] - baseline))
    low = max(18.0, float(baseline + 3 * 1.4826 * mad))
    high = max(45.0, low * 1.7)
    # Demand a difference even allowing for small local registration shifts.
    upper = cv.dilate(a, kernel)
    lower = cv.erode(a, kernel)
    beyond = np.maximum(b - offset - upper, lower - b + offset).max(axis=2)
    candidates = (
        interior & (beyond >= high) & ~cloud_like(before) & ~cloud_like(aligned)
    )
    _, labels, stats, _ = cv.connectedComponentsWithStats(np.uint8(candidates))
    strong = candidates & (stats[:, cv.CC_STAT_AREA][labels] >= 64)
    uncertain = overlap & (residual >= low) & ~strong
    classes = np.zeros(overlap.shape, np.uint8)
    classes[uncertain], classes[strong], classes[~overlap] = 1, 2, 255
    count = int(overlap.sum())
    metrics = {
        "overlap_pixels": count,
        "strong_pixels": int(strong.sum()),
        "uncertain_pixels": int(uncertain.sum()),
        "strong_fraction": float(strong.sum() / count),
        "uncertain_fraction": float(uncertain.sum() / count),
        "offset_bgr": offset.tolist(),
        "low_threshold": low,
        "high_threshold": high,
        "median_residual": float(baseline),
    }
    residual[~overlap] = 0
    return classes, np.clip(np.rint(residual), 0, 255).astype(np.uint8), metrics


def overlay(aligned, classes):
    colors = aligned.copy()
    colors[classes == 2] = (65, 55, 245)
    colors[classes == 1] = (30, 185, 255)
    colors[classes == 255] = 0
    return cv.addWeighted(colors, 0.65, aligned, 0.35, 0)
