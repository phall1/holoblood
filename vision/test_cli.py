import hashlib
import json
import subprocess
import sys
import tempfile
import unittest
from argparse import Namespace
from pathlib import Path
from unittest.mock import patch

import cv2 as cv
import numpy as np
from cli import compare, load

from analysis import extract, footprint, register_pair

ROOT = Path(__file__).resolve().parent
CASE = ROOT / "examples/aral"
BEFORE = CASE / "2000.jpg"
AFTER = CASE / "2014.jpg"


class VisionTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.directory = Path(tmp.name)
        self.out = self.directory / "comparison"

    def cli(self, *args, code=0):
        result = subprocess.run(
            [sys.executable, ROOT / "cli.py", *args],
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(result.returncode, code, result.stderr or result.stdout)
        return json.loads(result.stdout) if result.stdout else None

    def image(self, name):
        return cv.imread(str(self.out / f"{name}.png"), cv.IMREAD_UNCHANGED)

    def test_aral(self):
        report = self.cli("compare", BEFORE, AFTER, "--out", self.out)
        self.assertEqual(report, json.loads((self.out / "report.json").read_text()))
        included = json.loads((CASE / "result/report.json").read_text())
        self.assertEqual(report["sources"], included["sources"])
        for folder, run in [(self.out, report), (CASE / "result", included)]:
            hashes = {
                path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                for path in folder.glob("*.png")
            }
            self.assertEqual(len(hashes), 6)
            self.assertEqual(run["products"], hashes)
        self.assertGreater(report["registration"]["inliers"], 60)
        self.assertLess(report["registration"]["median_error_px"], 1)
        for name in ["before", "after", "change", "overlap", "residual", "classes"]:
            self.assertEqual(self.image(name).shape[:2], (720, 720))
        classes = self.image("classes")
        metrics = report["change"]
        self.assertEqual(int((classes == 2).sum()), metrics["strong_pixels"])
        self.assertEqual(int((classes == 1).sum()), metrics["uncertain_pixels"])
        self.assertTrue(np.array_equal(classes == 255, self.image("overlap") == 0))
        self.assertGreater(np.mean(classes[310:470, 285:365] == 2), 0.90)
        clouds = classes[:120, :250]
        self.assertLess(np.mean(clouds == 2), 0.03)
        self.assertGreater(np.mean(clouds == 1), 0.15)
        self.cli("compare", AFTER, BEFORE, "--out", self.out, code=2)
        self.assertEqual(report, json.loads((self.out / "report.json").read_text()))

    def test_ranking_and_weak_match(self):
        registry = ["--registry", self.directory]
        self.cli("register", BEFORE, "--id", "early", *registry, code=2)
        self.cli("register", BEFORE, "--id", "early", "--authorized", *registry)
        self.cli("register", AFTER, "--id", "late", "--authorized", *registry)
        result = self.cli("match", AFTER, *registry)
        self.assertEqual(result["best"], "late")
        self.assertEqual(result["references"][1]["id"], "early")
        self.assertTrue(result["references"][1]["accepted"])
        blank = self.directory / "blank.png"
        cv.imwrite(str(blank), np.zeros((300, 300), np.uint8))
        self.assertIsNone(self.cli("match", blank, *registry, code=1)["best"])
        report = self.cli("compare", BEFORE, blank, "--out", self.out, code=1)
        self.assertTrue(report["registration"]["reasons"])
        self.assertEqual(report["products"], {})
        self.assertEqual(list(self.out.iterdir()), [self.out / "report.json"])

    def test_native_alpha(self):
        path = self.directory / "alpha.png"
        for dtype in (np.uint8, np.uint16):
            image = np.full((64, 64, 4), np.iinfo(dtype).max, dtype=dtype)
            cv.imwrite(str(path), image)
            self.assertEqual(load(path)[0].shape, (64, 64, 3))
            image[0, 0, 3] -= 1
            cv.imwrite(str(path), image)
            with self.assertRaisesRegex(ValueError, "nonopaque alpha"):
                load(path)
        self.cli("compare", BEFORE, path, "--out", self.out, code=2)
        self.assertFalse(self.out.exists())

    def test_measured_overlap_boundary(self):
        # Both footprints cover exactly a quarter. Subpixel translation loses
        # one row and one column of fully supported interpolation samples.
        for shift, accepted in [(0.25, False), (0.0, True)]:
            matrix = np.array([[0.5, 0, shift], [0, 0.5, shift], [0, 0, 1]])
            area = footprint(matrix, (720, 720), (720, 720))
            self.assertEqual(area, 0.25)
            diag = {
                "accepted": True,
                "overlap_fraction": area,
                "homography": matrix.tolist(),
                "reasons": [],
            }
            out = self.directory / str(shift)
            with patch("cli.register_pair", return_value=diag):
                report = compare(Namespace(before=BEFORE, after=AFTER, out=out))
            self.assertEqual(diag["accepted"], accepted)
            self.assertEqual(report["status"], "ok" if accepted else "rejected")
            if accepted:
                self.assertEqual(diag["overlap_fraction"], 0.25)
            else:
                self.assertLess(diag["overlap_fraction"], 0.25)
                self.assertIn("measured overlap below 25%", diag["reasons"])
                self.assertIsNone(report["change"])
                self.assertEqual(report["products"], {})
                self.assertEqual(list(out.iterdir()), [out / "report.json"])

    def test_translation_and_exposure(self):
        source = cv.imread(str(BEFORE))
        moved = cv.warpAffine(
            cv.add(source, (6, 6, 6, 0)),
            np.float32([[1, 0, 60], [0, 1, 30]]),
            (720, 720),
        )
        path = self.directory / "moved.png"
        cv.imwrite(str(path), moved)
        report = self.cli("compare", BEFORE, path, "--out", self.out)
        matrix = np.asarray(report["registration"]["homography"])
        np.testing.assert_allclose(matrix[:2, 2], [-60, -30], atol=0.5)
        self.assertTrue((self.image("overlap")[:, -50:] == 0).all())
        self.assertTrue((self.image("residual")[:, -50:] == 0).all())
        self.assertEqual(report["change"]["strong_pixels"], 0)
        self.assertEqual(report["change"]["uncertain_pixels"], 0)

    def test_localized_matches_rejected(self):
        source = cv.imread(str(BEFORE))
        patch = np.zeros_like(source)
        patch[100:250, 100:250] = source[100:250, 100:250]
        diag = register_pair(extract(patch), extract(source))
        self.assertGreaterEqual(diag["inliers"], 12)
        self.assertFalse(diag["accepted"])
        self.assertLess(diag["coverage_fraction"], 0.08)

    def test_projective_alignment_and_unrelated_texture(self):
        source = cv.imread(str(BEFORE))
        corners = np.float32([[0, 0], [719, 0], [719, 719], [0, 719]])
        target = np.float32([[40, 35], [665, 8], [701, 680], [62, 630]])
        warped = cv.warpPerspective(
            source, cv.getPerspectiveTransform(corners, target), (720, 720)
        )
        reference = extract(source)
        diag = register_pair(extract(warped), reference)
        self.assertTrue(diag["accepted"], diag)
        recovered = cv.perspectiveTransform(
            target[:, None], np.asarray(diag["homography"])
        )
        np.testing.assert_allclose(recovered[:, 0], corners, atol=1)
        noise = np.random.default_rng(42).integers(
            256, size=source.shape, dtype=np.uint8
        )
        self.assertFalse(register_pair(extract(noise), reference)["accepted"])
