#!/usr/bin/env python3
"""The tests of src/mcp.rs, assertion for assertion, against any holo binary.

usage: parity/mcp_tests.py BINARY
"""
import base64, json, pathlib, struct, subprocess, sys, tempfile, unittest

HERE = pathlib.Path(__file__).resolve().parent.parent
HOLO = str(pathlib.Path(sys.argv.pop(1)).resolve())
MAX_LINE, MAX_SIDE = 1024 * 1024, 2048


class Mcp(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = pathlib.Path(folder.name)

    def holo(self, *args, stdin=b""):
        done = subprocess.run([HOLO, "--root", self.root, "-s", "test", *args], input=stdin, capture_output=True, cwd=HERE)
        self.assertEqual(done.returncode, 0, done.stderr)
        return done.stdout

    def exchange(self, stdin):
        return [json.loads(line) for line in self.holo("mcp", stdin=stdin).splitlines()]

    def request(self, name, args):
        call = {"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": name, "arguments": args}}
        return self.exchange(json.dumps(call).encode())[0]

    def result(self, name, args):
        return json.loads(self.request(name, args)["result"]["content"][0]["text"])

    def refused(self, name, args, says=""):
        reply = self.request(name, args)
        self.assertIs(reply["result"]["isError"], True, reply)
        self.assertIn(says, reply["result"]["content"][0]["text"])

    def test_resynchronizes_after_bad_frames_and_ignores_notifications(self):
        replies = self.exchange(b" " * (MAX_LINE + 1) + b"""{"jsonrpc":"2.0","id":1,"method":"ping"}
{
{"jsonrpc":"2.0","id":"init","method":"initialize","params":{"protocolVersion":"2025-06-18"}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
""")
        self.assertEqual(len(replies), 4)
        self.assertEqual([r["error"]["code"] for r in replies[:2]], [-32600, -32700])
        self.assertEqual((replies[2]["id"], replies[2]["result"]["protocolVersion"]), ("init", "2025-06-18"))
        listed = {tool["name"]: tool for tool in replies[3]["result"]["tools"]}
        self.assertLessEqual({"inspect", "query", "diff"}, listed.keys())
        schema = listed["materialize"]["inputSchema"]
        self.assertEqual(schema["required"], ["program"])
        self.assertEqual(schema["properties"]["program"]["type"], "object")
        self.assertIs(schema["properties"]["preview"]["default"], False)

    def test_plan_checks_the_encoded_reply_before_publication(self):
        self.refused("run", {"plan": {"create": True, "steps": [{"op": "script", "input": "return '\"'.repeat(300000);"}]}}, "encoded run response")
        self.assertEqual(json.loads(self.holo("list")), [])
        done = self.request("run", {"plan": {"create": True, "steps": [{"op": "view", "input": "graph"}]}})
        self.assertNotIn("isError", done["result"])
        self.assertEqual(json.loads(self.holo("export"))["world"]["view"], "graph")

    def test_compose_returns_an_optional_embedded_page(self):
        recipe = json.loads(self.holo("guide"))["compose"]["example"]
        self.assertEqual(len(self.request("compose", {"recipe": recipe})["result"]["content"]), 1)
        resource = self.request("compose", {"recipe": recipe, "html": True})["result"]["content"][1]["resource"]
        self.assertEqual(resource["mimeType"], "text/html")
        self.assertIn("class Runtime", resource["text"])

    def test_materialize_defaults_to_time_zero_and_no_inputs_or_image(self):
        program = {"version": 1, "size": 8, "nodes": {"clock": {"op": "time"}}, "outputs": {"seconds": "clock"}}
        content = self.request("materialize", {"program": program})["result"]["content"]
        self.assertEqual(len(content), 1)
        report = json.loads(content[0]["text"])
        self.assertEqual((report["receipt"]["revision"], report["outputs"]["seconds"]["max"]), (1, 0))

    def test_materialize_summarizes_one_frame_without_a_session(self):
        program = {"version": 1, "size": 4096, "nodes": {
            "bias": {"op": "input", "name": "offset"}, "t": {"op": "time"}, "value": {"op": "add", "args": ["bias", "t"]},
            "u": {"op": "u"}, "scaled": {"op": "mul", "args": ["value", "u"]}}, "outputs": {"signal": "scaled"}}
        self.refused("materialize", {"program": program, "time": 1.25})
        args = {"program": program, "time": 1.25, "inputs": {"offset": 0.5}}
        content = self.request("materialize", args)["result"]["content"]
        self.assertEqual([c["type"] for c in content], ["text"])
        self.assertLess(len(content[0]["text"]), 4096)
        report = json.loads(content[0]["text"])
        self.assertIsInstance(report["receipt"], dict)
        self.assertEqual((report["outputs"]["signal"]["len"], report["outputs"]["signal"]["max"]), (4096, 1.75))
        self.refused("materialize", {**args, "preview": True})
        self.assertEqual(list(self.root.iterdir()), [])

    def test_materialize_rejects_invalid_arguments_and_programs(self):
        for args in [{}, {"program": []}, {"program": "demo/orbit.holo"}, {"program": {}, "path": "demo/orbit.holo"},
                     {"program": {}, "inputs": {"speed": [1]}}, {"program": {}, "time": "0"}, {"program": {}, "preview": 1}]:
            self.assertEqual(self.request("materialize", args)["error"]["code"], -32602, args)
        self.refused("materialize", {"program": {}})
        self.refused("materialize", {"program": {}, "width": MAX_SIDE + 1}, "Frame dimensions")

    def test_materialize_appends_png_only_when_requested(self):
        program = json.loads((HERE / "demo/orbit.holo").read_text())
        content = self.request("materialize", {"program": program, "preview": True, "width": 341, "height": 192})["result"]["content"]
        self.assertEqual([c["type"] for c in content], ["text", "image"])
        self.assertEqual(content[1]["mimeType"], "image/png")
        self.assertEqual(struct.unpack(">II", base64.b64decode(content[1]["data"])[16:24]), (341, 192))

    def test_analysis_tools_use_the_selected_session(self):
        self.holo("open")
        self.holo("snapshot", "empty")
        self.holo("script", stdin=b'world.graph("hub", {});')
        self.holo("script", stdin=b'world.globe("earth", {});')
        report = self.result("inspect", {"width": 320})
        self.assertEqual((report["entities"], report["viewport"]["width"], report["viewport"]["height"]), (2, 320, 540))
        self.assertEqual(self.result("query", {"filter": {"kind": "node"}})["ids"], ["hub"])
        self.assertEqual(self.result("query", {})["count"], 2)
        self.assertEqual(self.result("diff", {})["added"], ["earth"])
        self.assertEqual(self.result("diff", {"key": "previous"})["from"], 1)
        self.assertEqual(self.result("diff", {"key": "empty"})["added"], ["earth", "hub"])
        self.assertEqual(json.loads(self.holo("export"))["world"]["revision"], 2)

    def test_analysis_rejects_invalid_and_oversized_requests(self):
        self.holo("open")
        for name, args in [("inspect", {"height": 0}), ("inspect", {"width": MAX_SIDE + 1}), ("query", {"filter": {"radius": 1}}),
                           ("diff", {"key": "../outside"}), ("diff", {})]:
            self.refused(name, args)

    def test_tools_are_scoped_and_bounded(self):
        self.holo("open")
        world = lambda: json.loads(self.holo("export"))["world"]
        self.assertEqual(self.request("read", {"path": "/"})["error"]["code"], -32602)
        self.assertEqual(self.request("preview", {"width": None})["error"]["code"], -32602)
        self.refused("preview", {"height": 2049})
        self.refused("snapshot", {"key": "../escape"})
        self.assertIsInstance(self.request("snapshot", {"key": "saved"})["result"]["content"], list)
        code = "world.timeline({time:12});"
        self.assertIsInstance(self.request("script", {"code": code, "dry_run": True})["result"]["content"][0]["text"], str)
        self.assertEqual(world()["time"], 0)
        self.request("script", {"code": code})
        self.assertEqual(world()["time"], 12)
        self.assertIsInstance(self.request("restore", {"key": "saved"})["result"]["content"], list)
        read = self.result("read", {})
        self.assertEqual((read["time"], read["revision"]), (0, 2))


if __name__ == "__main__":
    unittest.main()
