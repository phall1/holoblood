#!/usr/bin/env python3
"""tests/artifacts.rs, assertion for assertion, against any holo binary.

usage: parity/artifacts.py BINARY
"""
import json, pathlib, struct, subprocess, sys, tempfile, unittest

import frames

HERE = pathlib.Path(__file__).resolve().parent.parent
HOLO = str(pathlib.Path(sys.argv.pop(1)).resolve())
ORBIT, RESONANCE = "demo/orbit.holo", "demo/resonance.holo"
PROGRAM = """{
    "version":1, "size":8,
    "nodes":{
        "x":{"op":"input","name":"foo"},
        "u":{"op":"u"},
        "v":{"op":"mul","args":["x","u"]}
    },
    "outputs":{"y":"v"}
}"""


def run(*args, stdin=""):
    return subprocess.run([HOLO, *args], input=stdin.encode(), capture_output=True, cwd=HERE)


class Artifacts(unittest.TestCase):
    def eval(self, *args, stdin=""):
        out = run("eval", *args, stdin=stdin)
        self.assertEqual(out.returncode, 0, (args, out))
        return json.loads(out.stdout)

    def live(self, stdin):
        out = run("live", stdin=stdin)
        self.assertEqual(out.returncode, 0, out)
        return [json.loads(line) for line in out.stdout.splitlines()]

    def test_live_rejects_stale_writes_and_retains_phase_after_a_patch(self):
        program = json.loads((HERE / "demo/feedback.holo").read_text())
        rows = self.live("".join(json.dumps(r) + "\n" for r in [
            {"op": "load", "revision": 0, "program": program},
            {"op": "sample", "inputs": {"speed": 1}, "advance": True},
            {"op": "load", "revision": 0, "program": program},
            {"op": "patch", "edit": {"expect": {"new": None}, "nodes": {"new": {"op": "const", "value": 4}}}},
            {"op": "checkpoint"},
            {"op": "sample", "inputs": {"speed": 1}},
        ]))
        self.assertEqual(rows[0]["revision"], 1)
        self.assertEqual(rows[1]["state"]["angle"], 1)
        self.assertIn("stale", rows[2]["error"])
        self.assertEqual(rows[3]["revision"], 2)
        self.assertEqual(rows[4]["nodes"]["phase"]["value"], 1)
        self.assertEqual(rows[5]["outputs"]["phase"]["min"], 1)

    def test_orbit_reports_receipt_and_coordinates(self):
        result = self.eval(ORBIT, "--time", "0")
        for key in ["revision", "changed", "reused"]:
            self.assertIsNotNone(result["receipt"].get(key), key)
        for axis in "xyz":
            summary = result["outputs"][axis]
            self.assertEqual(summary["len"], 4096)
            self.assertLess(summary["min"], 0)
            self.assertGreater(summary["max"], 0)
        later = self.eval(ORBIT, "--time", "1")
        self.assertNotEqual(result["outputs"]["z"]["max"], later["outputs"]["z"]["max"])

    def test_stdin_scalar_scales_output(self):
        def peak(inputs):
            y = self.eval("-", "--inputs", inputs, stdin=PROGRAM)["outputs"]["y"]
            self.assertEqual(y["len"], 8)
            return y["max"]
        unit = peak('{"foo":1}')
        self.assertGreater(unit, 0)
        self.assertEqual(peak('{"foo":0.5}'), unit * 0.5)

    def test_stdin_rejects_invalid_programs_and_non_scalar_inputs(self):
        for invalid in ["{", "{}", PROGRAM.replace('"y":"v"', '"y":"missing"')]:
            self.assertNotEqual(run("eval", "-", "--inputs", '{"foo":1}', stdin=invalid).returncode, 0, invalid)
        for inputs in ["[]", '{"foo":[1]}', '{"foo":"1"}']:
            self.assertNotEqual(run("eval", "-", "--inputs", inputs, stdin=PROGRAM).returncode, 0, inputs)

    def test_oversized_live_line_resynchronizes_without_applying_its_suffix(self):
        rows = self.live(" " * 1_100_001 + '{"op":"guide"}\n{"op":"guide"}\n')
        self.assertEqual(len(rows), 2)
        self.assertEqual(rows[0]["error"], "oversized live request")
        self.assertEqual(rows[1]["format"], ".holo")

    def export(self, program, flag, name):
        with tempfile.TemporaryDirectory() as folder:
            path = pathlib.Path(folder, name)
            result = self.eval(program, flag, str(path))
            data = path.read_bytes()
            path.write_bytes(b"keep")
            self.assertNotEqual(run("eval", program, flag, str(path)).returncode, 0)
            self.assertEqual(path.read_bytes(), b"keep")
        return result, data

    def test_resonance_writes_one_second_of_audio(self):
        result, wav = self.export(RESONANCE, "--wav", "sound.wav")
        for channel in ["audio", "x", "y", "z"]:
            self.assertEqual(result["outputs"][channel]["len"], 48_000)
        self.assertEqual((wav[:4], wav[8:16]), (b"RIFF", b"WAVEfmt "))
        self.assertEqual(struct.unpack("<I", wav[24:28])[0], 48_000)
        size, = struct.unpack("<H", wav[32:34])
        data = wav.index(b"data") + 4
        length, = struct.unpack("<I", wav[data:data + 4])
        self.assertEqual(length, 48_000 * size)
        self.assertTrue(any(wav[data + 4:data + 4 + length]))

    def test_orbit_renders_headless_png(self):
        _, data = self.export(ORBIT, "--png", "orbit.png")
        with tempfile.NamedTemporaryFile(suffix=".png") as f:
            f.write(data)
            f.flush()
            self.assertTrue(frames.pixels(pathlib.Path(f.name)))


if __name__ == "__main__":
    unittest.main()
