from concurrent.futures import ProcessPoolExecutor, ThreadPoolExecutor
import json
import os
from pathlib import Path
import stat
import tempfile
import unittest
from unittest import mock

if __package__:
    from . import audit
else:
    import audit


class AuditTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "audit"
        self.log = self.root / "events.jsonl"
        self.head = self.root / "head"
        self.key = self.root / "key"
        audit.init(self.root)

    def test_chain_and_idempotent_setup(self):
        self.assertEqual(audit.verify(self.root)["count"], 0)
        event = {"scope": ["南", "north\nwest"], "rows": 42}
        first = audit.append(self.root, event)
        before = self.log.read_bytes()
        audit.init(self.root)
        last = audit.append(self.root, event)
        self.assertTrue(self.log.read_bytes().startswith(before))
        self.assertRegex(first, r"^[0-9a-f]{64}$")
        self.assertNotEqual(first, last)
        row = json.loads(self.log.read_bytes().splitlines()[1])
        self.assertEqual(row["previous"], first)
        self.assertEqual(row["event"], event)
        self.assertEqual(audit.verify(self.root), {"ok": True, "count": 2, "head": last})

    def test_private_modes_enforced(self):
        audit.append(self.root, {})
        for path in [self.root, self.key, self.log, self.head]:
            with self.subTest(path=path):
                mode = 0o700 if path == self.root else 0o600
                self.assertEqual(stat.S_IMODE(path.stat().st_mode), mode)
                path.chmod(mode | 0o040)
                with self.assertRaises(PermissionError):
                    audit.append(self.root, {})
                path.chmod(mode)

    def test_missing_and_linked_key(self):
        other = self.root.parent / "other"
        self.key.rename(other)
        with self.assertRaises(FileNotFoundError):
            audit.init(self.root)
        self.key.symlink_to(other)
        with self.assertRaises(OSError):
            audit.verify(self.root)
        self.key.unlink()
        os.link(other, self.key)
        with self.assertRaises(PermissionError):
            audit.verify(self.root)

    def test_modified_reordered_or_truncated_log(self):
        audit.append(self.root, {"rows": 5})
        audit.append(self.root, {"rows": 6})
        a, b = self.log.read_bytes().splitlines(keepends=True)
        for altered in (a.replace(b'"rows":5', b'"rows":7') + b, b + a,
                        a + b + b, a + b[:-1], a, b"", b"[" * 10000):
            self.log.write_bytes(altered)
            with self.assertRaises(ValueError):
                audit.verify(self.root)
            with self.assertRaises(ValueError):
                audit.append(self.root, {})
            self.assertEqual(self.log.read_bytes(), altered)

    def test_forged_head_and_wrong_key(self):
        empty = self.head.read_bytes()
        audit.append(self.root, {})
        valid = self.head.read_bytes()
        self.head.write_bytes(empty.rsplit(b":", 1)[0] + b":" + valid.rsplit(b":", 1)[1])
        self.log.write_bytes(b"")
        with self.assertRaises(ValueError):
            audit.verify(self.root)
        self.head.write_bytes(empty)
        self.key.write_bytes(bytes(32))
        with self.assertRaises(ValueError):
            audit.verify(self.root)

    def test_joint_rollback_requires_external_checkpoint(self):
        audit.append(self.root, {"rows": 1})
        old_log, old_head = self.log.read_bytes(), self.head.read_bytes()
        checkpoint = audit.append(self.root, {"rows": 2})
        self.log.write_bytes(old_log)
        self.head.write_bytes(old_head)
        self.assertNotEqual(audit.verify(self.root)["head"], checkpoint)

    def test_interrupted_commit_fails_closed(self):
        with mock.patch.object(audit.os, "replace", side_effect=OSError):
            with self.assertRaises(OSError):
                audit.append(self.root, {})
        with self.assertRaises(ValueError):
            audit.init(self.root)
        with self.assertRaises(ValueError):
            audit.append(self.root, {})

    def test_invalid_event_leaves_trail_intact(self):
        for event in ([], {"x": float("nan")}, {1: "x"}):
            with self.assertRaises(ValueError):
                audit.append(self.root, event)
        self.assertEqual(audit.verify(self.root)["count"], 0)

    def test_concurrent_writers(self):
        receipts = []
        for pool in (ProcessPoolExecutor, ThreadPoolExecutor):
            with pool(max_workers=4) as workers:
                receipts.extend(workers.map(audit.append, [self.root] * 12, [{}] * 12))
        self.assertEqual(audit.verify(self.root)["count"], 24)
        rows = [json.loads(line) for line in self.log.read_bytes().splitlines()]
        self.assertCountEqual(receipts, [row["receipt"] for row in rows])


if __name__ == "__main__":
    unittest.main()
