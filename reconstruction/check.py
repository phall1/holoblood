# /// script
# requires-python = "==3.12.14"
# dependencies = ["numpy==2.2.6", "opencv-python-headless==4.12.0.88"]
# ///
"""End-to-end real stereo regression. Optional argument: Adirondack-perfect.zip."""

import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

import cv2
import numpy as np
import stereo


def verify_cloud(out, report):
    maps = np.load(out / "maps.npz")
    mask = maps["mask"]
    assert mask.shape == (497, 720)
    assert np.all(maps["lr_px"][mask] <= 1)
    assert np.all(maps["residual_gray"][mask] <= 24)
    assert np.all(maps["confidence"][mask] >= 0.25)
    assert mask.sum() == report["accepted"]
    header, body = (out / "surface.ply").read_bytes().split(b"end_header\n", 1)
    assert f"element vertex {mask.sum()}".encode() in header
    vertices = np.frombuffer(
        body, [("xyz", "<f4", 3), ("rgb", "u1", 3)], count=int(mask.sum())
    )
    faces = np.frombuffer(body, [("n", "u1"), ("v", "<i4", 3)], offset=vertices.nbytes)
    assert np.all(faces["n"] == 3) and len(faces) == report["triangles"]
    assert faces["v"].min() >= 0 and faces["v"].max() < len(vertices)
    x, y, z = vertices["xyz"].T
    # Reproject to original calibration independently of the working intrinsics.
    rows, cols = np.nonzero(mask)
    np.testing.assert_allclose(4161.221 * x / -z + 1445.577, cols * 4 + 1.5, atol=0.001)
    np.testing.assert_allclose(4161.221 * y / z + 984.686, rows * 4 + 1.5, atol=0.001)
    expected = 4161.221 * 0.176252 / (maps["disparity_px"][mask] * 4 + 209.059)
    np.testing.assert_allclose(-z, expected, rtol=1e-6)


def verify_world(out, report):
    world = json.loads((out / "world.json").read_text())
    assert world["format"] == "holorune.world/1"
    mesh = world["world"]["entities"]["stereo"]
    assert mesh["source"] == stereo.URL and mesh["status"] == "inferred"
    assert mesh["data"]["stereo"]["sha256"] == report["sha256"]
    assert 0 < len(mesh["data"]["points"]) == 3 * report["world_triangles"] <= 480000


def verify_previews(out):
    with np.load(out / "maps.npz") as maps:
        for name in ("disparity", "residual", "confidence", "mask"):
            image = cv2.imread(str(out / f"{name}.png"), cv2.IMREAD_GRAYSCALE)
            assert image is not None and image.shape == maps["mask"].shape
            assert image.max() > image.min()
            if name == "mask":
                np.testing.assert_array_equal(image, maps["mask"] * 255)


def main():
    files = stereo.fixture(Path(sys.argv[1]) if len(sys.argv) > 1 else None)
    with TemporaryDirectory() as tmp:
        out = Path(tmp) / "run"
        report = stereo.reconstruct(files, stereo.URL, out)
        score = report["evaluation"]
        assert score["coverage"] > 0.65
        assert score["median_abs_px"] < 0.4
        assert score["bad_2px"] < 0.08
        verify_cloud(out, report)
        verify_world(out, report)
        verify_previews(out)
        with np.testing.assert_raises(ValueError):
            stereo.calibration(files["calib.txt"].replace(b"dymax=0", b"dymax=1"))
        print("Adirondack passed:", score)


if __name__ == "__main__":
    main()
