# /// script
# requires-python = "==3.12.14"
# dependencies = ["numpy==2.2.6", "opencv-python-headless==4.12.0.88"]
# ///
"""Recover a visible surface from rectified Middlebury stereo images."""

import argparse
import hashlib
import io
import json
import zipfile
from pathlib import Path
from urllib.request import Request, urlopen

import cv2
import numpy as np

URL = "https://vision.middlebury.edu/stereo/data/scenes2014/zip/Adirondack-perfect.zip"
SHA = "df1d9fdde1780dcba9b045898324226132405b33ad1d3fde399d2ce4b619c85a"
FILES = ("im0.png", "im1.png", "calib.txt")


def fixture(archive):
    if archive:
        raw = archive.read_bytes()
    else:
        request = Request(
            URL, headers={"User-Agent": "HoloRune/1.0 (Middlebury stereo evaluation)"}
        )
        with urlopen(request, timeout=90) as response:
            raw = response.read(102406252)
    if hashlib.sha256(raw).hexdigest() != SHA:
        raise ValueError("Unexpected Adirondack archive SHA-256")
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        return {f: z.read("Adirondack-perfect/" + f) for f in (*FILES, "disp0.pfm")}


def intrinsic(text):
    matrix = np.array([row.split() for row in text.strip("[]").split(";")], dtype=float)
    if matrix.shape != (3, 3) or not np.isfinite(matrix).all():
        raise ValueError("Expected a finite 3x3 intrinsic matrix")
    f, cx, cy = matrix[0, 0], matrix[0, 2], matrix[1, 2]
    if f <= 0 or not np.array_equal(matrix, [[f, 0, cx], [0, f, cy], [0, 0, 1]]):
        raise ValueError("Expected square pixels and zero skew")
    return matrix


def calibration(raw):
    fields = dict(line.split("=", 1) for line in raw.decode().splitlines() if line)
    expected = intrinsic(fields["cam0"])
    right = intrinsic(fields["cam1"])
    offset, baseline = float(fields["doffs"]), float(fields["baseline"])
    expected[0, 2] += offset
    if (
        not np.allclose(right, expected, atol=0.002, rtol=0)
        or float(fields["dymax"]) != 0
    ):
        raise ValueError("Expected rectified cameras with matching doffs")
    if not 0 < baseline < 1e7:
        raise ValueError("Invalid calibration")
    return fields


def prepare(files, fields):
    w, h = int(fields["width"]), int(fields["height"])
    if not (64 <= w <= 8192 and 64 <= h <= 8192):
        raise ValueError("Unsupported dimensions")
    scale = min(1, 720 / max(w, h))
    size = round(w * scale), round(h * scale)
    images = []
    for name in FILES[:2]:
        image = cv2.imdecode(np.frombuffer(files[name], "u1"), cv2.IMREAD_COLOR)
        if image is None or image.shape[:2] != (h, w):
            raise ValueError(f"{name} does not match calibration")
        images.append(cv2.resize(image, size, interpolation=cv2.INTER_AREA))
    sx, sy = size[0] / w, size[1] / h
    intrinsics = intrinsic(fields["cam0"])
    intrinsics[:2, 2] += 0.5
    intrinsics[:2] *= [[sx], [sy]]
    intrinsics[:2, 2] -= 0.5
    n = int(np.ceil(int(fields["ndisp"]) * sx / 16)) * 16
    if not 0 < n < size[0] / 2:
        raise ValueError("Invalid disparity range")
    return images, {
        "K": intrinsics.tolist(),
        "baseline_m": float(fields["baseline"]) / 1000,
        "doffs": float(fields["doffs"]) * sx,
        "ndisp": n,
        "sx": sx,
        "sy": sy,
    }


def match(images, camera):
    left, right = [cv2.cvtColor(im, cv2.COLOR_BGR2GRAY) for im in images]
    n = camera["ndisp"]

    def disparity(a, b, minimum):
        matcher = cv2.StereoSGBM_create(
            minDisparity=minimum,
            numDisparities=n,
            blockSize=5,
            P1=200,
            P2=800,
            uniquenessRatio=8,
            speckleWindowSize=60,
            speckleRange=2,
            disp12MaxDiff=1,
        )
        return matcher.compute(a, b).astype("f4") / 16

    d = disparity(left, right, 0)
    reverse = disparity(right, left, 1 - n)
    y, x = np.indices(d.shape, dtype="f4")
    rx = x - d
    back = cv2.remap(reverse, rx, y, cv2.INTER_NEAREST, borderValue=-n)
    warp = cv2.remap(right.astype("f4"), rx, y, cv2.INTER_LINEAR)
    lr = abs(d + back)
    photo = abs(left - warp)
    valid = (d >= 0) & (back > -n) & (d + camera["doffs"] > 0)
    score = np.where(valid, np.exp(-lr - photo / 24), 0)
    mask = valid & (lr <= 1) & (photo <= 24) & (score >= 0.25)
    return {
        "disparity_px": d,
        "lr_px": lr,
        "residual_gray": photo,
        "confidence": score,
        "mask": mask,
    }


def evaluate(pfm, maps, camera):
    # This file's scale magnitude is a display convention; values are pixels.
    magic, dims, scale, data = pfm.split(b"\n", 3)
    if (magic, dims, scale) != (b"Pf", b"2880 1988", b"-0.003922"):
        raise ValueError("Unexpected reference disparity")
    ref = np.frombuffer(data, "<f4").reshape(1988, 2880)[::-1]
    shape = maps["mask"].shape
    truth = (
        cv2.resize(ref, shape[::-1], interpolation=cv2.INTER_NEAREST_EXACT)
        * camera["sx"]
    )
    known = np.isfinite(truth)
    selected = maps["mask"] & known
    error = abs(maps["disparity_px"][selected] - truth[selected])
    if error.size == 0:
        raise ValueError("No reference overlap")
    return {
        "compared": int(error.size),
        "coverage": float(selected.sum() / known.sum()),
        "median_abs_px": float(np.median(error)),
        "bad_2px": float((error > 2).mean()),
    }


def geometry(maps, camera):
    mask = maps["mask"]
    row, col = np.nonzero(mask)
    k = np.array(camera["K"])
    z = k[0, 0] * camera["baseline_m"] / (maps["disparity_px"][mask] + camera["doffs"])
    x = (col - k[0, 2]) * z / k[0, 0]
    y = (row - k[1, 2]) * z / k[1, 1]
    points = np.column_stack((x, -y, -z)).astype("<f4")
    if not len(points) or not np.all(np.abs(points) <= 1e7):
        raise ValueError("No usable geometry")
    indices = np.full(mask.shape, -1, dtype=np.int32)
    indices[mask] = np.arange(len(points))
    return points, indices


def faces(indices, points, step):
    # Require an entire supported patch, including every interior pixel.
    grid = indices[::step, ::step]
    supported = np.ones((grid.shape[0] - 1, grid.shape[1] - 1), bool)
    near = np.full(supported.shape, np.inf)
    far = np.zeros_like(near)
    for dy in range(step + 1):
        for dx in range(step + 1):
            ix = indices[dy::step, dx::step][: near.shape[0], : near.shape[1]]
            supported &= ix >= 0
            depth = -points[ix, 2]
            near = np.minimum(near, depth)
            far = np.maximum(far, depth)
    i, j = np.nonzero(supported & (far <= near * 1.04))
    a, b, c, d = grid[i, j], grid[i + 1, j], grid[i + 1, j + 1], grid[i, j + 1]
    if not len(i):
        raise ValueError("No supported surface patches")
    return np.column_stack((a, b, c, a, c, d)).reshape(-1, 3)


def write_ply(path, points, colors, triangles, hashes):
    header = f"""ply
format binary_little_endian 1.0
comment inferred stereo metres X-right Y-up Z-back; see report.json
comment input_sha256 {json.dumps(hashes)}
element vertex {len(points)}
property float x
property float y
property float z
property uchar red
property uchar green
property uchar blue
element face {len(triangles)}
property list uchar int vertex_indices
end_header
"""
    vertices = np.empty(len(points), [("xyz", "<f4", 3), ("rgb", "u1", 3)])
    vertices["xyz"], vertices["rgb"] = points, colors
    records = np.empty(len(triangles), [("n", "u1"), ("indices", "<i4", 3)])
    records["n"], records["indices"] = 3, triangles
    with path.open("wb") as stream:
        stream.write(header.encode())
        vertices.tofile(stream)
        records.tofile(stream)


def write_world(path, triangles, report):
    target = np.median(triangles, axis=0).tolist()
    entity = {
        "kind": "mesh",
        "label": "Rectified stereo · visible surface",
        "size": 1,
        "status": "inferred",
        "color": "#aeb5bb",
        "source": report["source"],
        "data": {"points": triangles.astype(float).round(6).tolist(), "stereo": report},
    }
    world = {"camera": {"target": target, "pitch": 0}, "entities": {"stereo": entity}}
    path.write_text(
        json.dumps(
            {"format": "holorune.world/1", "world": world},
            allow_nan=False,
            separators=(",", ":"),
        )
    )


def reconstruct(files, source, out):
    fields = calibration(files["calib.txt"])
    images, camera = prepare(files, fields)
    maps = match(images, camera)
    points, indices = geometry(maps, camera)
    dense = faces(indices, points, 1)
    coarse = faces(indices, points, 3)
    hashes = {name: hashlib.sha256(data).hexdigest() for name, data in files.items()}
    report = {
        "source": source,
        "sha256": hashes,
        "calibration": fields,
        "working": camera,
        "method": f"OpenCV {cv2.__version__} StereoSGBM",
        "status": "inferred",
        "axes": "metres, left optical center, right/up/back",
        "shape_hw": indices.shape,
        "accepted": len(points),
        "triangles": len(dense),
        "world_triangles": len(coarse),
    }
    if "disp0.pfm" in files:
        report["evaluation"] = evaluate(files["disp0.pfm"], maps, camera)
    out.mkdir(parents=True, exist_ok=False)
    np.savez_compressed(out / "maps.npz", **maps)
    previews = {
        "disparity": maps["disparity_px"] / camera["ndisp"],
        "residual": maps["residual_gray"] / 48,
        "confidence": maps["confidence"],
        "mask": maps["mask"],
    }
    for name, values in previews.items():
        pixels = np.rint(np.clip(values, 0, 1) * 255).astype("u1")
        if not cv2.imwrite(str(out / f"{name}.png"), pixels):
            raise OSError(f"Could not save {name} preview")
    write_ply(
        out / "surface.ply", points, images[0][maps["mask"]][:, ::-1], dense, hashes
    )
    write_world(out / "world.json", points[coarse.ravel()], report)
    (out / "report.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument(
        "--download",
        action="store_true",
        help="download Middlebury Adirondack (~98 MiB)",
    )
    inputs.add_argument("--archive", type=Path, help="existing Adirondack-perfect.zip")
    inputs.add_argument(
        "--pair", type=Path, help="rectified im0.png, im1.png and calib.txt directory"
    )
    parser.add_argument(
        "--source", help="public citation or local identifier for --pair"
    )
    parser.add_argument("out", type=Path, help="new output directory")
    args = parser.parse_args()
    if args.out.exists():
        parser.error("Output directory already exists")
    if args.pair:
        if (
            not args.source
            or not args.source.strip()
            or len(args.source.encode()) > 2048
        ):
            parser.error("--pair requires --source (1–2048 bytes)")
        files = {name: (args.pair / name).read_bytes() for name in FILES}
        source = args.source
    else:
        files, source = fixture(args.archive), URL
    print(json.dumps(reconstruct(files, source, args.out), indent=2))


if __name__ == "__main__":
    main()
