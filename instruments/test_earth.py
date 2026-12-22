# /// script
# requires-python = ">=3.11"
# dependencies = ["sgp4==2.25"]
# ///
"""Offline regression checks on CelesTrak and NOAA snapshots."""

import json
import math
import re
import unittest

from sgp4.exporter import export_omm

import earth


class EarthTests(unittest.TestCase):
    def test_demo_and_visibility(self):
        text = (earth.HERE.parent / "demo/earth/orbits.js").read_text()
        for track in json.loads(
            re.search(r"^const tracks = (.+);$", text, re.MULTILINE)[1]
        ):
            sat = earth.satellite(track["data"]["elements"])
            for row in track["data"]["samples"]:
                self.assertEqual(earth.sample(sat, row[0]), row)
                for p in earth.footprint(row[1:], math.radians(10)):
                    normal = [v / math.hypot(*p) for v in p]
                    ray = [v - n for v, n in zip(row[1:], normal)]
                    sine = sum(v * n for v, n in zip(ray, normal)) / math.hypot(*ray)
                    self.assertAlmostEqual(
                        math.degrees(math.asin(sine)), 10, delta=0.001
                    )

    def test_tle(self):
        # CelesTrak GP GROUP=stations FORMAT=tle, fetched 2026-12-22 UTC.
        tle = [
            "1 25544U 98067A   26355.57619859  .00004169  00000+0  81143-4 0  9991",
            "2 25544  51.6323  92.6251 0006942 152.4222 207.7137 15.49941858600801",
        ]
        sat = earth.satellite(tle)
        self.assertEqual(sat.satnum, 25544)
        fields = export_omm(sat, "ISS")
        self.assertEqual(
            earth.sample(sat, 1797897600),
            earth.sample(earth.satellite(fields), 1797897600),
        )
        with self.assertRaises(ValueError):
            earth.satellite([tle[0][:-1] + "2", tle[1]])
        with self.assertRaises(ValueError):
            earth.satellite(dict(fields, REF_FRAME="ITRF"))

    def test_malformed_records(self):
        for fields in (None, {}, {"EPOCH": 0}):
            with self.subTest(fields=fields), self.assertRaises(TypeError):
                earth.satellite(fields)
        with self.assertRaises(ValueError):
            earth.satellite([None, None])

    def test_metar(self):
        data = json.loads((earth.HERE / "wind.json").read_text())
        self.assertEqual(data["source"], earth.METAR)
        self.assertEqual(len(earth.wind(data)["steps"]), 29)
        for rows in earth.station_reports(data).values():
            frame = earth.basis(0, 0)
            keys = earth.wind_keys(frame, rows, sorted(rows))
            self.assertEqual(keys[-1]["time"], max(rows) + 5400)
            self.assertEqual(keys[-1]["points"], [[0, 0, 0]] * 9)
            for key in keys:
                r = rows.get(key["time"])
                x, y, z = key["points"][-1]
                if not r or not r["wspd"] or r["wdir"] in (None, "VRB", 0):
                    self.assertEqual((x, y, z), (0, 0, 0))
                    continue
                self.assertAlmostEqual(
                    math.hypot(x, y, z), r["wspd"] * 0.005, delta=1e-6
                )
                self.assertAlmostEqual(
                    math.remainder(math.degrees(math.atan2(-x, -y)) - r["wdir"], 360),
                    0,
                    delta=0.01,
                )


if __name__ == "__main__":
    unittest.main()
