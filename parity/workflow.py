#!/usr/bin/env python3
"""tests/workflow.rs, assertion for assertion, against any holo binary.

usage: parity/workflow.py BINARY
"""
import base64, json, pathlib, struct, subprocess, sys, tempfile, unittest

HERE = pathlib.Path(__file__).resolve().parent.parent
HOLO = str(pathlib.Path(sys.argv.pop(1)).resolve())


class Workflow(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)

    def run_holo(self, *args, stdin="", ok=True):
        p = subprocess.run([HOLO, "--root", self.dir.name, *args], input=stdin.encode(), capture_output=True, cwd=HERE)
        self.assertEqual(p.returncode == 0, ok, (args, p.stdout[-400:], p.stderr[-400:]))
        return json.loads(p.stdout if ok else p.stderr)

    def test_agent_session_round_trip(self):
        run = self.run_holo
        self.assertEqual(run("demo")["entities"], 46)
        run("demo", ok=False)
        run("snapshot", "before")
        before = run("export")
        for code in ["world.remove('earth'); throw Error('stop')", "world.graph('ghost',{links:['missing']})",
                     "world.put('bad',{kind:'surface',data:{values:[[1,2],[3]]}})", "world.put('bad',{kind:'node',status:'observed'})",
                     "world.camera({distance:-1})"]:
            run("script", stdin=code, ok=False)
        run("script", "--dry-run", stdin="world.remove('earth')")
        self.assertEqual(run("export"), before)
        run("script", "demo/check.js")
        for file in ["graph", "field", "investigation", "room"]:
            run("script", f"demo/{file}.js")
            self.assertGreater(run("inspect")["viewport"]["triangles"], 100)
        run("branch", "copy", "--from", "before")
        self.assertEqual(run("-s", "copy", "export"), before)
        run("-s", "imported", "import", "-", stdin=json.dumps(before))
        self.assertEqual(run("-s", "imported", "export"), before)
        run("restore", "before")
        self.assertEqual(run("query", '{"kind":"node"}')["count"], 18)

    def test_ncsx_goal_object_scene(self):
        run = self.run_holo
        run("open")
        got = run("script", "demo/ncsx.js")["result"]
        self.assertEqual((got["coils"], got["coil_triangles"], got["plasma_triangles"]), (18, 9216, 1728))
        self.assertEqual(run("inspect")["entities"], 19)
        self.assertEqual(run("query", '{"kind":"mesh"}')["count"], 19)
        run("script", "demo/ncsx.js")
        self.assertEqual(run("inspect")["entities"], 19)

    def test_live_telemetry_measure_and_undo(self):
        run = self.run_holo
        run("open")
        run("stream", stdin=json.dumps({"source": "test", "tracks": {"a": [[0, 0, 0, 0], [2, 2, 0, 0]], "b": [[0, 0, 0, 0]]}}))
        run("timeline", "--time", "1")
        self.assertEqual(run("measure", "a", "b")["distance"], 1)
        self.assertEqual(run("timeline", "--time", "1")["revision"], 2)
        self.assertEqual(run("restore")["time"], 0)
        run("ingest", "demo/quakes.geojson")
        self.assertEqual(run("watch", "--once")["entities"], 4)

    def test_rejects_unreadable_nested_data(self):
        self.run_holo("open")
        props = {}
        for _ in range(80): props = {"data": props}
        self.run_holo("ingest", ok=False, stdin=json.dumps({"type": "FeatureCollection", "features": [
            {"type": "Feature", "geometry": {"type": "Point", "coordinates": [0, 0]}, "properties": props}]}))
        self.assertEqual(self.run_holo("open")["revision"], 0)

    def test_earth_observations_and_predictions(self):
        run = self.run_holo
        run("open")
        for file in ["weather", "orbits"]: run("script", f"demo/earth/{file}.js")
        self.assertEqual(run("query", '{"status":"predicted"}')["count"], 2)
        self.assertEqual(run("query", '{"status":"observed"}')["count"], 12)

    def test_mcp_preview_is_a_png_from_the_active_session(self):
        self.run_holo("demo")
        request = {"jsonrpc": "2.0", "id": 42, "method": "tools/call", "params": {"name": "preview", "arguments": {"width": 341, "height": 192}}}
        response = self.run_holo("mcp", stdin=json.dumps(request) + "\n")
        self.assertEqual(response["id"], 42)
        image = response["result"]["content"][0]
        self.assertEqual(image["mimeType"], "image/png")
        self.assertEqual(struct.unpack(">II", base64.b64decode(image["data"], validate=True)[16:24]), (341, 192))

    def test_layout_and_section_are_reversible(self):
        run = self.run_holo
        run("demo")
        run("script", "demo/graph.js")
        before = run("export")
        run("snapshot", "map")
        run("layout")
        depths = lambda: [e["data"]["graph_position"][2] for e in run("export")["world"]["entities"].values() if e.get("data") and "graph_position" in e["data"]]
        self.assertTrue(any(abs(z) > 0.01 for z in depths()))
        run("layout", "--planar")
        self.assertTrue(all(z == 0 for z in depths()))
        run("slice", "x", "-0.4", "0.4")
        run("explode", "1.5")
        run("restore", "map")
        self.assertEqual(run("export")["world"]["entities"], before["world"]["entities"])

    def test_density_session_shares_counts_between_scripts_and_cli(self):
        run = self.run_holo
        run("density", "--source", "fixture", stdin="20,30\n20,30\n")
        cell = run("cell", "20", "30")
        self.assertEqual(cell["count"], 2)
        self.assertEqual(run("open")["density"]["nodes"], 2)
        result = run("script", stdin="world.select('earth');return world.cell(20,30)")["result"]
        for key in ["lon", "lat", "count", "west", "east", "north", "south"]: self.assertEqual(result[key], cell[key])
        self.assertEqual(run("inspect")["density"]["nodes"], 2)
        run("locate", "0", ok=False)
        run("-s", "bad", "density", "--source", "fixture", stdin="20,30\n20,91\n", ok=False)
        self.assertEqual(run("list"), ["default"])
        self.assertEqual(run("branch", "copy")["density"]["nodes"], 2)


unittest.main()
