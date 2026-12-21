"""Offline checks: python3 -B -m unittest maritime.test_access"""

from copy import deepcopy
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

if __package__:
    from . import access
else:
    import access


NOW = 1767225600
STAMP = "2026-01-01T00:00:00Z"
READ = {"read": True, "max_age_seconds": 60}


@unittest.skipUnless(os.name == "posix", "POSIX account required")
class AccessTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "policy.json"
        self.me = f"uid:{os.getuid()}"
        self.other = f"uid:{os.getuid() + 1}"
        self.docs = {
            "ais": {"fetched": STAMP, "vessels": [{"points": [[NOW, 1, 2]]}]},
            "registry": {"fetched": STAMP, "edges": []},
            "ports": {"fetched": STAMP, "ports": []},
            "sanctions": {"fetched": STAMP, "vessels": []},
        }
        self.configure(dict.fromkeys(self.docs, READ))

    def configure(self, grants):
        operators = {self.me: grants, self.other: {"registry": READ}}
        self.path.write_text(json.dumps({"operators": operators}), encoding="utf-8")
        self.path.chmod(0o600)

    def export(self, now=NOW):
        return access.authorize(self.path, self.docs, now)

    def test_account_is_kernel_identity(self):
        self.configure({"ports": READ})
        with patch.dict(os.environ, USER=self.other, LOGNAME=self.other, SUDO_UID=self.other):
            self.assertEqual(access.principal(), self.me)
            self.assertEqual(self.export(), {"ports": self.docs["ports"]})
        with patch.object(access, "principal", return_value=self.other):
            self.assertEqual(self.export(), {"registry": self.docs["registry"]})
        with patch.object(access, "principal", return_value="uid:99999999999"):
            self.assertEqual(self.export(), {})
        with patch.object(os, "geteuid", return_value=os.getuid() + 1):
            self.assertEqual(self.export(), {})

    def test_no_denied_metadata_or_cached_grants(self):
        self.assertEqual(self.export(), self.docs)
        self.docs.update(errors={"ais": "private"}, AIS=self.docs["ais"], operator=self.other)
        self.configure({"ais": {**READ, "read": False}, "ports": READ})
        self.assertEqual(self.export(), {"ports": self.docs["ports"]})
        self.configure({})
        self.assertEqual(self.export(), {})

    def test_exact_ids_and_strict_rules(self):
        for source in ("AIS", "*", "ais ", "registry.json", "errors", "port"):
            with self.subTest(source=source):
                self.configure({"ports": READ, source: READ})
                self.assertEqual(self.export(), {})
        rules = [None, [], True, {}, {"read": True}, {"max_age_seconds": 60},
                 {**READ, "write": True}, {**READ, "read": 1}, {**READ, "read": "false"}]
        rules.extend({**READ, "max_age_seconds": age}
                     for age in [True, 0, -1, 1.5, "60", None, float("nan"), float("inf")])
        for rule in rules:
            with self.subTest(rule=rule):
                self.configure({"ports": READ, "registry": rule})
                self.assertEqual(self.export(), {})

    def test_malformed_policy_denies_all(self):
        valid = self.path.read_bytes()
        for raw in [b"", b"\xff", b"[]", b"null", b'{"operators":[]}', b"[" * 2000,
                    valid + b" " * 1048576, valid.replace(b'"read":', b'"read":false,"read":'),
                    valid.replace(self.other.encode(), b"uid:01"),
                    valid.replace(b'"operators":', b'"operators":{},"operators":')]:
            with self.subTest(prefix=raw[:60]):
                self.path.write_bytes(raw)
                self.assertEqual(self.export(), {})

    def test_missing_and_unsafe_policy(self):
        link = self.path.with_suffix(".link")
        link.symlink_to(self.path)
        self.assertEqual(access.authorize(link, self.docs, NOW), {})
        link.unlink()
        link.hardlink_to(self.path)
        self.assertEqual(self.export(), {})
        link.unlink()
        for mode in (0o620, 0o602):
            self.path.chmod(mode)
            self.assertEqual(self.export(), {})
        self.path.unlink()
        self.assertEqual(self.export(), {})
        os.mkfifo(self.path)
        self.assertEqual(self.export(), {})

    def test_expiry_per_source_and_invalid_clock(self):
        self.configure({"ports": READ, "registry": {**READ, "max_age_seconds": 61}})
        self.assertEqual(set(self.export(NOW + 59.99)), {"ports", "registry"})
        self.assertEqual(set(self.export(NOW + 60)), {"registry"})
        self.assertEqual(self.export(NOW + 61), {})
        for now in (NOW - 0.01, None, True, str(NOW), float("inf"), float("nan"), 10**400):
            self.assertEqual(self.export(now), {})

    def test_bad_snapshot_isolated(self):
        self.configure({"ports": READ, "registry": READ})
        malformed = [None, [], {}, {"fetched": STAMP, "edges": []}]
        malformed.extend({"ports": [], "fetched": stamp} for stamp in
                         [NOW, None, STAMP[:-1], STAMP + "\n", "2026-02-30T00:00:00Z"])
        for doc in malformed:
            with self.subTest(doc=doc):
                self.docs["ports"] = doc
                self.assertEqual(self.export(), {"registry": self.docs["registry"]})

    def test_ais_history_expires_without_changing_input(self):
        self.configure({"ais": READ})
        rows = self.docs["ais"]["vessels"]
        rows[0]["points"].insert(0, [NOW - 60, 3, 4])
        rows.append({"name": "private", "points": [[NOW - 61, 5, 6]]})
        original = deepcopy(self.docs)
        self.assertEqual(self.export()["ais"]["vessels"], [{"points": [[NOW, 1, 2]]}])
        self.assertEqual(self.docs, original)
        rows.pop(0)
        self.assertEqual(self.export(), {})

    def test_mislabeled_or_mixed_snapshot_cannot_bypass_ais_grant(self):
        self.configure({"sanctions": READ, "ports": READ})
        self.docs["sanctions"] = self.docs["ais"]
        self.docs["ports"].update(self.docs["ais"])
        self.assertEqual(self.export(), {})

    def test_invalid_ais_times(self):
        self.configure({"ais": READ})
        for point in (None, [], [True, 0, 0], [NOW + 1, 1, 2], [str(NOW), 1, 2]):
            self.docs["ais"]["vessels"][0]["points"] = [[NOW, 0, 0], point]
            self.assertEqual(self.export(NOW + 2), {})


if __name__ == "__main__":
    unittest.main()
