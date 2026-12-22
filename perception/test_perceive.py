"""Offline integration checks; requires `perceive.py fetch --research --example`."""

import base64
import io
import tempfile
import unittest
from argparse import Namespace
from pathlib import Path
from unittest.mock import patch

import numpy as np
from assets import CACHE, PINS, digest
from perceive import analyze as analyze_frame
from perceive import run
from PIL import Image

ARAL = Path(__file__).resolve().parents[1] / "vision/examples/aral/2000.jpg"


def analyze(query, research, cache=CACHE):
    args = Namespace(
        command="analyze",
        query=query,
        research=research,
        cache=cache,
        images=[ARAL, CACHE / "dc8.jpg"],
    )
    with patch("socket.socket.connect", side_effect=AssertionError("offline")):
        return run(args)["images"]


class Evidence(unittest.TestCase):
    def test_oversized_panorama_rejected_before_ocr(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "panorama.png"
            Image.new("RGB", (32768, 16)).save(path)
            with self.assertRaisesRegex(ValueError, "32767 pixels per side"):
                analyze_frame(path, {}, None)

    def test_real_evidence(self):
        self.assertEqual(digest(CACHE / "dc8.jpg"), PINS["dc8.jpg"][1])
        plane, lake = analyze("an airplane flying above snowy mountains", True)
        self.assertEqual(plane["sha256"], PINS["dc8.jpg"][1])
        self.assertGreater(plane["cosine"], lake["cosine"])
        self.assertEqual(len(plane["embedding"]), 512)
        self.assertAlmostEqual(np.linalg.norm(plane["embedding"]), 1, places=5)
        self.assertEqual(plane["detections"][0]["label"], "airplane")
        self.assertIn("1960", [word["text"] for word in lake["words"]])
        seg = plane["segmentation"]
        labels = {entry["label"] for entry in seg["classes"]}
        self.assertTrue({"mountain", "airplane", "sky"} <= labels)
        png = base64.b64decode(seg["class_ids_png_base64"])
        with Image.open(io.BytesIO(png)) as mask:
            self.assertEqual(mask.size, (128, 128))
            for entry in seg["classes"]:
                self.assertEqual(mask.histogram()[entry["id"]], entry["cells"])

    def test_reverse_query_without_segformer(self):
        lake, plane = analyze("satellite image of a lake", False)
        self.assertEqual(lake["sha256"], digest(ARAL))
        self.assertGreater(lake["cosine"], plane["cosine"])
        self.assertNotIn("segmentation", lake)

    def test_reject_bad_assets_before_inference(self):
        with tempfile.TemporaryDirectory() as folder:
            cache = Path(folder)
            (cache / "clip.onnx").write_bytes(b"incomplete")
            with self.assertRaisesRegex(ValueError, "sha256 mismatch"):
                analyze("sky", False, cache)


if __name__ == "__main__":
    unittest.main()
