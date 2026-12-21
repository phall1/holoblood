"""Exercise authorization, rendering and publication together."""
import hashlib
import json
import os
import unittest
from datetime import datetime
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

if __package__:
    from . import access, audit, scoped
else:
    import access
    import audit
    import scoped


ROOT = Path(__file__).resolve().parent
HOLO = Path(os.environ.get("HOLO", ROOT.parent / "target/debug/holo"))


class ExportTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        base = Path(directory.name)
        self.policy = base / "policy"
        self.log = base / "log"
        self.out = base / "out.html"
        audit.init(self.log)
        self.policy.write_text(json.dumps({"operators": {access.principal(): {
            "ports": {"read": True, "max_age_seconds": 86400}
        }}}))
        data = ROOT / "data"
        ports = json.loads((data / "ports.json").read_text())
        self.now = datetime.strptime(ports["fetched"], "%Y-%m-%dT%H:%M:%S%z").timestamp() + 1
        self.args = self.policy, data, self.log, self.out, HOLO

    def test_denial_has_receipt_and_no_output(self):
        self.policy.write_text('{"operators":{}}')
        with self.assertRaises(PermissionError):
            scoped.export(*self.args)
        self.assertFalse(self.out.exists())
        self.assertEqual(audit.verify(self.log)["count"], 1)

    def test_failed_audit_blocks_publication(self):
        def render(directory, docs, binary):
            page = directory / "view.html"
            page.write_text("test")
            return page

        with patch.object(scoped.time, "time", return_value=self.now), \
                patch.object(scoped, "compile_page", render), \
                patch.object(audit, "append", side_effect=OSError("storage unavailable")), \
                self.assertRaises(OSError):
            scoped.export(*self.args)
        self.assertFalse(self.out.exists())

    @unittest.skipUnless(HOLO.is_file(), "build holo or set HOLO")
    def test_authorized_bundle(self):
        with patch.object(scoped.time, "time", return_value=self.now):
            result = scoped.export(*self.args)
            with self.assertRaises(FileExistsError):
                scoped.export(*self.args)
        self.assertEqual(self.out.stat().st_mode & 0o777, 0o600)
        self.assertEqual(result["sha256"], hashlib.sha256(self.out.read_bytes()).hexdigest())
        self.assertEqual(result["sources"], ["ports"])
        bundle = json.loads(self.out.read_text().split('id="bundle">', 1)[1].split("</script>", 1)[0])
        self.assertTrue(bundle["query"]["scoped"])
        self.assertTrue(bundle["data"]["ports"]["ports"])
        for key in ("ais", "registry", "sanctions"):
            self.assertEqual(bundle["data"][key], {"withheld": True})

    def test_revocation_during_audit(self):
        def revoke(log, event):
            self.policy.write_text('{"operators":{}}')
            return "receipt"

        with patch.object(scoped.time, "time", return_value=self.now), \
                patch.object(scoped, "compile_page", return_value=self.policy), \
                patch.object(audit, "append", revoke), self.assertRaises(PermissionError):
            scoped.export(*self.args)
        self.assertFalse(self.out.exists())
