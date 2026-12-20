from contextlib import closing
import http.client
import io
import json
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from urllib.parse import urlsplit
from unittest import mock

if __package__:
    from . import serve
else:
    import serve


class ServerTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.data = Path(tmp.name)
        self.page = self.data / "map.html"
        self.page.write_bytes(b"<h1>map</h1>")
        self.docs = {"ais": {"n": 1}, "ports": [], "registry": {"a": [2]}, "sanctions": {}}
        for name, doc in self.docs.items():
            (self.data / f"{name}.json").write_bytes(json.dumps(doc).encode())
        self.server = serve.Server(self.page, self.data, 0)
        self.addCleanup(self.server.server_close)
        thread = threading.Thread(target=self.server.serve_forever, args=(0.01,))
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(self.server.shutdown)

    def request(self, path="/snapshots.json", method="GET", **headers):
        client = http.client.HTTPConnection(*self.server.server_address, timeout=3)
        try:
            client.request(method, path, headers=headers)
            response = client.getresponse()
            return response.status, response.headers, response.read()
        finally:
            client.close()

    def test_routes(self):
        self.assertEqual(self.server.server_address[0], "127.0.0.1")
        status, headers, body = self.request("/")
        self.assertEqual((status, body), (200, self.page.read_bytes()))
        self.assertEqual(headers["Cache-Control"], "no-store")
        self.assertEqual(self.request("/", "HEAD")[2], b"")
        for path in ("/data/", "/ais.json", "/../map.html", "/%2e%2e/serve.py"):
            self.assertEqual(self.request(path)[0], 404)
        for host in ("attacker.example", "localhost.attacker.example", "127.0.0.1:0"):
            self.assertEqual(self.request(Host=host)[0], 403)

    def test_json_revalidation_and_replacement(self):
        status, headers, body = self.request(Origin="https://example.org")
        self.assertEqual((status, json.loads(body)), (200, self.docs))
        self.assertNotIn("Access-Control-Allow-Origin", headers)
        conditional = {"If-None-Match": headers["ETag"]}
        status, response, body = self.request(**conditional)
        self.assertEqual((status, response["ETag"], body), (304, headers["ETag"], b""))
        replacement = self.data / "tmp"
        raw = b'{"number":1.000000000000000001}'
        replacement.write_bytes(raw)
        replacement.replace(self.data / "ais.json")
        status, response, body = self.request(**conditional)
        self.assertEqual(status, 200)
        self.assertNotEqual(response["ETag"], headers["ETag"])
        self.assertIn(raw, body)
        self.server.errors["ais"] = "Refresh failed"
        status, _, body = self.request(**{"If-None-Match": response["ETag"]})
        self.assertEqual(status, 200)
        self.assertEqual(json.loads(body)["errors"], self.server.errors)

    def test_bad_data(self):
        path = self.data / "ais.json"
        path.unlink()
        self.assertEqual(self.request()[0], 503)
        path.symlink_to(self.data / "ports.json")
        self.assertEqual(self.request()[0], 503)
        path.unlink()
        with mock.patch.object(serve, "SNAPSHOT_LIMIT", 32):
            for raw in (b"", b"{", b"\xff", b"NaN", b"[]" + b" " * 31,
                        b'{"a":1,"a":2}', b'[{"a":1,"\\u0061":2}]'):
                path.write_bytes(raw)
                status, headers, body = self.request()
                self.assertEqual(status, 503)
                self.assertIn("ais", json.loads(body)["errors"])
                self.assertEqual(headers["Cache-Control"], "no-store")


class RefreshTests(unittest.TestCase):
    def test_cli_runs_collectors_from_repo_root(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            folder = root / "maritime"
            data = folder / "custom snapshots"
            data.mkdir(parents=True)
            shutil.copyfile(serve.__file__, folder / "serve.py")
            (folder / "page.html").write_bytes(b"map")
            for name in serve.SCRIPTS:
                (data / f"{name}.json").write_bytes(b"{}")
            (folder / "ais.py").write_text(
                "from pathlib import Path\n"
                "import sys\n"
                "assert Path.cwd() == Path(__file__).parent.parent\n"
                "assert sys.argv[1] == '--output'\n"
                "Path(sys.argv[2]).write_bytes(b'[1]')\n"
            )
            (folder / "ports.py").write_text("raise SystemExit(3)\n")
            command = [sys.executable, "serve.py", "page.html", "--port", "0", "--data", data.name,
                       "--refresh", "ais", "--refresh", "ports", "--interval", "60"]
            with subprocess.Popen(command, cwd=folder, stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE, text=True) as proc:
                try:
                    url = urlsplit(proc.stdout.readline().strip())
                    self.assertEqual(url.hostname, "127.0.0.1")
                    deadline = time.monotonic() + 5
                    while time.monotonic() < deadline:
                        with closing(http.client.HTTPConnection(url.netloc, timeout=2)) as client:
                            client.request("GET", "/snapshots.json")
                            body = json.load(client.getresponse())
                        if "ports" in body.get("errors", {}):
                            break
                        time.sleep(0.05)
                    self.assertEqual(body["ais"], [1])
                    self.assertEqual(body["ports"], {})
                    self.assertIn("ports", body["errors"])
                finally:
                    proc.send_signal(signal.SIGINT)
                    _, log = proc.communicate(timeout=5)
                self.assertIn("ports refresh failed", log)

    def test_periodic_failure_and_recovery(self):
        errors = {}
        rounds = []
        stop = threading.Event()

        def wait(seconds):
            rounds.append((seconds, errors.copy()))
            if len(rounds) == 2:
                stop.set()

        failure = subprocess.CalledProcessError(1, "ais")
        with mock.patch.object(stop, "wait", wait), mock.patch.object(
            subprocess, "run", side_effect=[failure, None, None, None]
        ) as run, mock.patch("sys.stderr", new_callable=io.StringIO) as log:
            serve.refresh(["ais", "ports"], 60, errors, stop, serve.HERE / "data")
        self.assertIn("ais refresh failed", log.getvalue())
        self.assertIn("ais", rounds[0][1])
        self.assertEqual(rounds[1], (60, {}))
        for call, name in zip(run.call_args_list, ["ais", "ports"] * 2):
            self.assertEqual(call.args[0], [sys.executable, str(serve.HERE / f"{name}.py"),
                                            "--output", str(serve.HERE / "data" / f"{name}.json")])
            self.assertEqual(call.kwargs["cwd"], serve.HERE.parent)
            self.assertTrue(call.kwargs["check"])

    def test_cli_rejects_invalid_arguments(self):
        for args in (["--interval", "nan"], ["--interval", "0"], ["--refresh", "../other"],
                     ["--refresh", "ais", "--interval", "59.99"],
                     ["--data", "elsewhere", "--refresh", "registry"],
                     ["--data", "elsewhere", "--refresh", "ais", "--refresh", "sanctions"]):
            result = subprocess.run([sys.executable, serve.__file__, "page.html", *args],
                                    capture_output=True, timeout=5)
            self.assertEqual(result.returncode, 2)
            self.assertNotIn(b"No such file", result.stderr)


if __name__ == "__main__":
    unittest.main()
