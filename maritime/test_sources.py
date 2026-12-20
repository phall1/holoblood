"""Offline source checks: python3 -B -m unittest maritime.test_sources"""

import csv
import gzip
import hashlib
import io
import json
import sys
import unittest
from datetime import datetime, timezone
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

if __package__:
    from . import ais, ports, registry, sanctions
else:
    import ais
    import ports
    import registry
    import sanctions


FETCHED = datetime(2026, 1, 2, tzinfo=timezone.utc)
NOW = int(FETCHED.timestamp())
SHIP = dict(imo=1020643, mmsi=228492700, shipType=70, name=" @ECO MISTRAL@@ ")


def report(timestamp=NOW, lon=26, lat=60, mmsi=SHIP["mmsi"]):
    return {"mmsi": mmsi, "geometry": {"coordinates": [lon, lat]},
            "properties": {"timestampExternal": timestamp * 1000 + 999}}


class AisTests(unittest.TestCase):
    def test_newest_valid_report_wins_before_rounding(self):
        earlier = report(lon=10)
        earlier["properties"]["timestampExternal"] -= 1
        features = [report(), earlier, report(NOW - 1), report(lon=181)]
        for order in (features, features[::-1]):
            self.assertEqual(ais.positions({"features": order}, NOW), {"228492700": [NOW, 26, 60]})

    def test_duplicate_keys_disqualify_both_even_across_types(self):
        for duplicate in (dict(imo="1020643", mmsi=300000001),
                          dict(imo=9826902, mmsi="228492700")):
            for code in (60, 80):
                with self.subTest(duplicate=duplicate, code=code):
                    other = dict(SHIP, **duplicate, shipType=code)
                    self.assertEqual(list(ais.identities([SHIP, other])), [])

    def test_identity_validation(self):
        for change in (dict(name=" @@ "), dict(shipType=69), dict(shipType=90),
                       dict(imo=1020644), dict(mmsi=128492700), dict(mmsi=22849270)):
            with self.subTest(change=change):
                self.assertEqual(list(ais.identities([dict(SHIP, **change)])), [])
        for code, kind in ((70, "Cargo"), (79, "Cargo"), (80, "Tanker"), (89, "Tanker")):
            self.assertEqual(list(ais.identities([dict(SHIP, shipType=code)])), [
                dict(imo="1020643", mmsi="228492700", name="ECO MISTRAL", type=kind)
            ])

    def test_report_bounds_and_empty_join(self):
        edge = report(NOW - 3600, -180, 90)
        self.assertEqual(ais.positions({"features": [edge]}, NOW),
                         {"228492700": [NOW - 3600, -180, 90]})
        for bad in (report(NOW - 3601), report(NOW + 1), report(lon=181),
                    report(lat=-91), report(mmsi=300000001)):
            with self.subTest(report=bad), self.assertRaises(ValueError):
                ais.snapshot([SHIP], {"features": [bad]}, FETCHED, [])

    def test_history_requires_both_keys_and_replaces_same_second(self):
        history = dict(imo="1020643", mmsi="228492700", points=[
            [NOW + 1, 0, 0], [NOW, 1, 1], [NOW - 86400, 2, 2], [NOW - 86401, 3, 3]])
        locations = {"features": [report()]}
        data = ais.snapshot([SHIP], locations, FETCHED, [history])
        self.assertEqual(data["vessels"][0]["points"], [[NOW - 86400, 2, 2], [NOW, 26, 60]])
        for old in (dict(history, imo="9826902"), dict(history, mmsi="300000001")):
            data = ais.snapshot([SHIP], locations, FETCHED, [old])
            self.assertEqual(data["vessels"][0]["points"], [[NOW, 26, 60]])
        history["points"] = [[NOW - i, 0, 0] for i in range(1, 70)]
        data = ais.snapshot([SHIP], locations, FETCHED, [history])
        self.assertEqual([p[0] for p in data["vessels"][0]["points"]], list(range(NOW - 63, NOW + 1)))

    def test_fetch_plain_and_gzip(self):
        for compressed in (False, True):
            payload = json.dumps([SHIP]).encode()
            response = io.BytesIO(gzip.compress(payload) if compressed else payload)
            response.headers = {"Content-Encoding": "gzip"} if compressed else {}
            with patch.object(ais, "urlopen", return_value=response):
                self.assertEqual(ais.fetch("vessels"), [SHIP])

    def test_rejected_payload_preserves_previous_file(self):
        with TemporaryDirectory() as directory:
            path = Path(directory) / "ais.json"
            ais.save(path, {"vessels": []})
            original = path.read_bytes()
            for invalid in (float("nan"), "x" * 2_000_000):
                with self.assertRaises(ValueError):
                    ais.save(path, {"bad": invalid})
                self.assertEqual(path.read_bytes(), original)


REASON = "carrying oil and/or oil-related products that originated in Russia from a place in Russia to a third country"
LISTING = {
    "Designation Type": "Ship", "Regime Name": "The Russia (Sanctions) (EU Exit) Regulations 2019",
    "Name type": " Primary Name ", "UK Statement of Reasons": "For " + REASON.replace("oil ", "oil\n ") + ".",
    "IMO number": " IMO 9826902 ", "Unique ID": "RUS2176", "Name 6": " KOROLEV PROSPECT ",
    "Date Designated": "31/07/2024", "Current believed flag of ship": " Gabon ", "Previous flag": "",
}


def uk_export(*rows):
    stream = io.StringIO(newline="")
    stream.write("Report Date: 01/01/2026\r\n")
    writer = csv.DictWriter(stream, fieldnames=LISTING)
    writer.writeheader()
    writer.writerows(rows)
    stream.seek(0)
    return stream


class SanctionsTests(unittest.TestCase):
    def test_publication_records_archive_only_when_used(self):
        raw = uk_export(LISTING).read().replace("01/01/2026", "17-Dec-2026").encode("utf-8-sig")
        with TemporaryDirectory() as directory:
            output = Path(directory) / "sanctions.json"
            for url in ("https://example.org/source.csv", sanctions.SOURCE):
                with self.subTest(url=url), patch.object(sanctions, "OUTPUT", output), \
                        patch.object(sanctions, "urlopen", return_value=io.BytesIO(raw)) as fetch, \
                        patch("sys.stdout", io.StringIO()):
                    sanctions.main(url)
                    fetch.assert_called_once_with(url, timeout=60)
                    data = json.loads(output.read_bytes())
                    self.assertEqual(data["source"], sanctions.SOURCE)
                    self.assertEqual(data.get("archive"), url if url != sanctions.SOURCE else None)
                    self.assertEqual(data["reportDate"], "2026-12-17")
                    self.assertEqual(data["vessels"][0]["date"], "2024-07-31")
                    self.assertEqual(list(output.parent.iterdir()), [output])

    def test_report_date_separate_from_designation(self):
        csv_text = uk_export(LISTING).read().replace("01/01/2026", "17-Dec-2026")
        date, rows = sanctions.report(io.StringIO(csv_text))
        self.assertEqual(date, "2026-12-17")
        self.assertEqual(rows[0]["date"], "2024-07-31")
        with self.assertRaises(ValueError):
            sanctions.report(io.StringIO(csv_text.replace("17-Dec", "31-Feb")))

    def test_primary_listing_and_repeated_excluded_fields(self):
        repeated = {**LISTING, "Previous flag": "Other"}
        self.assertEqual(sanctions.vessels(uk_export(LISTING, repeated)), [
            dict(imo="9826902", name="KOROLEV PROSPECT", reference="RUS2176",
                 date="2024-07-31", flag="Gabon", regime=LISTING["Regime Name"], reason=REASON)
        ])

    def test_only_primary_russia_ship_with_exact_carriage_clause(self):
        for field, value in (
            ("Designation Type", "Entity"), ("Name type", "Alias"),
            ("Regime Name", LISTING["Regime Name"] + " amended"),
            ("UK Statement of Reasons", REASON.replace("originated in Russia", "originated elsewhere")),
            ("UK Statement of Reasons", REASON.replace("carrying", "trading")),
            ("UK Statement of Reasons", REASON.replace("third country", "third countrywide")),
        ):
            with self.subTest(value=value):
                self.assertIsNone(sanctions.vessel({**LISTING, field: value}))

    def test_invalid_and_conflicting_exports_fail_closed(self):
        for field, value in (("IMO number", "9826903"), ("IMO number", "0123450"), ("Name 6", " "),
                             ("Unique ID", ""), ("Date Designated", "31/02/2024")):
            with self.subTest(field=field), self.assertRaises(ValueError):
                sanctions.vessel({**LISTING, field: value})
        conflict = {**LISTING, "Unique ID": "RUS9999"}
        for stream in (io.StringIO("unexpected\n"), uk_export(), uk_export(LISTING, conflict)):
            with self.assertRaises(ValueError):
                sanctions.vessels(stream)


def archive(*rows):
    header = "World Port Index Number,Main Port Name,Country Code,Longitude,Latitude,UN/LOCODE"
    return gzip.compress("\n".join((header, *rows)).encode("utf-8-sig"))


PORT = "400.0,Seydisfjordur,Iceland,-14,65.2666667,IS SEY"


class PortTests(unittest.TestCase):
    def parse(self, *rows):
        data = archive(*rows)
        with patch.object(ports, "SHA256", hashlib.sha256(data).hexdigest()):
            return ports.ports_from_archive(data)

    def test_known_duplicate_numbers(self):
        rows = self.parse("46135.0,Lekki,Nigeria,4,6,NG LKK", PORT,
                          "400.0,Seydhisfjordhur,Iceland,-14,65.2666667,IS SEY",
                          "46135.0,Escravos Oil Terminal,Nigeria,5,5.5,NG ESC")
        self.assertEqual([r["id"] for r in rows], ["WPI-400", "WPI-46135-NGESC", "WPI-46135-NGLKK"])
        self.assertEqual(rows[0]["lat"], 65.266667)

    def test_checksum_duplicate_and_invalid_fields(self):
        with self.assertRaisesRegex(ValueError, "checksum"):
            ports.ports_from_archive(b"not gzip")
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            self.parse(PORT, PORT)
        for bad in ("1,,UK,1,1,", "1,A, ,1,1,", "1,A,UK,nan,1,", "1,A,UK,1,91,"):
            with self.subTest(row=bad), self.assertRaises(ValueError):
                self.parse(bad)


class PublicationTests(unittest.TestCase):
    def check_failed_write(self, module, operation):
        with TemporaryDirectory() as directory:
            output = Path(directory) / module.OUTPUT.name
            output.write_bytes(b'{"vessels":[]}')
            with patch.object(module, "OUTPUT", output), patch.object(sys, "argv", [module.__name__]):
                with patch.object(Path, operation, side_effect=OSError("publication failed")) as failure:
                    with self.assertRaisesRegex(OSError, "publication failed"):
                        module.main()
                    failure.assert_called_once()
                    if operation == "replace":
                        failure.assert_called_once_with(output)
            self.assertEqual(output.read_bytes(), b'{"vessels":[]}')
            self.assertEqual(list(output.parent.iterdir()), [output])

    def test_registry(self):
        for operation in ("write_text", "replace"):
            with self.subTest(operation=operation), patch.object(registry, "urlopen", return_value=io.BytesIO()), \
                    patch.object(registry, "edges", return_value=[dict(imo="9826902", company_id="123")]):
                self.check_failed_write(registry, operation)

    def test_ais(self):
        for operation in ("write_text", "replace"):
            with self.subTest(operation=operation), patch.object(ais, "datetime") as clock, \
                    patch.object(ais, "fetch", side_effect=[[SHIP], {"features": [report()]}]):
                clock.now.return_value = FETCHED
                self.check_failed_write(ais, operation)

    def test_sanctions(self):
        for operation in ("write_text", "replace"):
            response = io.BytesIO(uk_export(LISTING).read().encode("utf-8-sig"))
            with self.subTest(operation=operation), patch.object(sanctions, "urlopen", return_value=response):
                self.check_failed_write(sanctions, operation)

    def test_ports(self):
        data = archive(PORT)
        for operation in ("write_text", "replace"):
            with self.subTest(operation=operation), patch.object(ports, "urlopen", return_value=io.BytesIO(data)), \
                    patch.object(ports, "SHA256", hashlib.sha256(data).hexdigest()):
                self.check_failed_write(ports, operation)


class BundledDataTests(unittest.TestCase):
    def rows(self, module, key, identity):
        data = json.loads(module.OUTPUT.read_bytes())
        self.assertEqual(data["source"], module.SOURCE)
        fetched = datetime.strptime(data["fetched"], "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=timezone.utc)
        rows = data[key]
        self.assertTrue(rows)
        self.assertEqual(len({r[identity] for r in rows}), len(rows))
        self.assertTrue(all(r["name"].strip() for r in rows))
        return rows, int(fetched.timestamp())

    def test_ais(self):
        rows, now = self.rows(ais, "vessels", "imo")
        self.assertEqual(len({r["mmsi"] for r in rows}), len(rows))
        for row in rows:
            self.assertTrue(ais.valid_imo(row["imo"]))
            self.assertRegex(row["mmsi"], r"^[2-7][0-9]{8}$")
            self.assertIn(row["type"], ("Cargo", "Tanker"))
            times = [p[0] for p in row["points"]]
            self.assertTrue(1 <= len(times) <= 64)
            self.assertEqual(times, sorted(set(times)))
            self.assertGreaterEqual(times[0], now - 86400)
            self.assertTrue(now - 3600 <= times[-1] <= now)
            for _, lon, lat in row["points"]:
                self.assertTrue(-180 <= lon <= 180 and -90 <= lat <= 90)

    def test_sanctions(self):
        rows, _ = self.rows(sanctions, "vessels", "imo")
        data = json.loads(sanctions.OUTPUT.read_bytes())
        datetime.strptime(data["reportDate"], "%Y-%m-%d")
        self.assertIn("Open Government Licence v3.0", data["attribution"])
        self.assertEqual(data["license"], "https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/")
        self.assertTrue(data["changes"])
        self.assertEqual(len({r["reference"] for r in rows}), len(rows))
        for row in rows:
            self.assertTrue(sanctions.valid_imo(row["imo"]))
            self.assertEqual(row["regime"], sanctions.REGIME)
            self.assertIsNotNone(sanctions.OIL.fullmatch(row["reason"]))
            if row["date"]:
                datetime.strptime(row["date"], "%Y-%m-%d")

    def test_pinned_ports(self):
        rows, _ = self.rows(ports, "ports", "id")
        self.assertEqual(len(rows), 3806)
        for row in rows:
            self.assertRegex(row["id"], r"^WPI-\d+(?:-[A-Z0-9]{5})?$")
            self.assertTrue(row["country"].strip())
            self.assertTrue(-180 <= row["lon"] <= 180 and -90 <= row["lat"] <= 90)


if __name__ == "__main__":
    unittest.main()
