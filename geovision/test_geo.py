import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import cv2 as cv
import numpy as np
from geo import enu, pose, skyline
from sample import sample

ROOT = Path(__file__).resolve().parent
TILE = ROOT.parent / "terrain/rainier.json"


class Rainier(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        sample(self.folder)
        self.image = cv.imread(str(self.folder / "view.png"))
        self.views = json.loads((self.folder / "views.json").read_text())
        self.controls = json.loads((self.folder / "controls.json").read_text())
        self.tile = json.loads(TILE.read_text())

    def cli(self, mode, image, config, *args):
        run = subprocess.run(
            [
                sys.executable,
                ROOT / "geo.py",
                mode,
                image,
                config,
                *args,
                "--out",
                "result",
            ],
            check=False,
            cwd=self.folder,
            capture_output=True,
            text=True,
        )
        self.assertEqual(run.returncode, 0, run.stderr)
        report = json.loads(run.stdout)
        self.assertEqual(
            report, json.loads((self.folder / "result/report.json").read_text())
        )
        self.assertEqual(
            cv.imread(str(self.folder / "result/preview.png")).shape, self.image.shape
        )
        return report

    def test_match(self):
        report = self.cli("skyline", "view.png", "views.json", "--terrain", TILE)
        self.assertEqual(report["ranking"][0]["id"], "yaw-0")
        self.assertLess(report["ranking"][0]["holdout_mae_px"], 1)

    def test_pose(self):
        report = self.cli("pose", "targets.png", "controls.json")
        self.assertLess(report["holdout"]["rmse_px"], 1)
        np.testing.assert_allclose(report["center_enu_m"], [0, 0, 1800], atol=10)
        np.testing.assert_allclose(
            report["enu_to_camera"], [[1, 0, 0], [0, 0, -1], [0, 1, 0]], atol=0.001
        )

    def test_off_center_crop(self):
        # A low camera sees every target above its optical axis.
        image = np.zeros((900, 800, 3), dtype=np.uint8)
        self.controls["intrinsics"][3] = 450
        for row in self.controls["fit"] + self.controls["holdout"]:
            east, north, up = enu(np.array(row[:3]), self.controls["origin"])
            row[3:] = [400 + 1250 * east / north, 450 - 1250 * up / north]
        baseline = pose(image.copy(), self.controls, 2)
        cropped = pose(image[:400], self.controls, 2)
        self.assertEqual(cropped["status"], "validated")
        np.testing.assert_allclose(cropped["center_enu_m"], baseline["center_enu_m"])

    def test_holdout_does_not_move_pose(self):
        baseline = pose(self.image, self.controls, 2)
        self.controls["holdout"][0][-1] += 30
        result = pose(self.image, self.controls, 2)
        self.assertEqual(result["status"], "rejected")
        self.assertEqual(result["center_enu_m"], baseline["center_enu_m"])

    def test_repeated_control(self):
        self.controls["holdout"][0] = self.controls["fit"][0]
        with self.assertRaisesRegex(ValueError, "duplicate"):
            pose(self.image, self.controls, 2)

    def test_collinear(self):
        for row in self.controls["fit"]:
            row[-1] = 100
        with self.assertRaisesRegex(ValueError, "degenerate"):
            pose(self.image, self.controls, 2)

    def test_tie(self):
        refs = self.views["references"]
        refs.append({**refs[0], "id": "same"})
        self.assertEqual(
            skyline(self.image, self.views, self.tile, 3)["status"], "ambiguous"
        )

    def test_blank(self):
        self.image.fill(100)
        self.assertEqual(
            skyline(self.image, self.views, self.tile, 3)["status"],
            "insufficient_signal",
        )

    def test_wrong_holdout(self):
        self.image[:, 600:] = np.roll(self.image[:, 600:], 30, axis=0)
        result = skyline(self.image, self.views, self.tile, 3)
        self.assertEqual(result["status"], "poor_fit")
        self.assertLess(result["ranking"][0]["fit_mae_px"], 1)
