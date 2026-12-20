"""Refresh Baltic cargo and tanker observations: python3 maritime/ais.py

Each run samples the latest reports once. Repeat a few minutes apart to
accumulate trails. AIS identities and positions are self-reported.
Terms: https://www.digitraffic.fi/en/terms-of-service/
"""

import argparse
import gzip
import json
import re
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.request import Request, urlopen


API = "https://meri.digitraffic.fi/api/ais/v1/"
SOURCE = "https://www.digitraffic.fi/en/marine-traffic/"
OUTPUT = Path(__file__).with_name("data") / "ais.json"


def fetch(endpoint):
    request = Request(API + endpoint, headers={
        "Digitraffic-User": "Holorune/AIS 1.0",
        "Accept-Encoding": "gzip",
    })
    with urlopen(request, timeout=30) as response:
        data = response.read()
        if response.headers.get("Content-Encoding") == "gzip":
            data = gzip.decompress(data)
    return json.loads(data)


def valid_imo(imo):
    if not re.fullmatch(r"[1-9][0-9]{6}", imo):
        return False
    total = sum(int(digit) * weight for digit, weight in zip(imo[:6], range(7, 1, -1)))
    return total % 10 == int(imo[-1])


def identities(metadata):
    imo_counts = Counter(str(row.get("imo")) for row in metadata)
    mmsi_counts = Counter(str(row.get("mmsi")) for row in metadata)
    for row in metadata:
        code = row.get("shipType") or 0
        name = (row.get("name") or "").strip(" @")
        if not name or not 70 <= code < 90:
            continue
        imo, mmsi = str(row.get("imo")), str(row.get("mmsi"))
        if not valid_imo(imo) or imo_counts[imo] != 1 or mmsi_counts[mmsi] != 1:
            continue
        if re.fullmatch(r"[2-7][0-9]{8}", mmsi):
            yield dict(imo=imo, name=name, mmsi=mmsi, type="Cargo" if code < 80 else "Tanker")


def positions(locations, now):
    reports = {}
    for feature in locations["features"]:
        timestamp = feature["properties"]["timestampExternal"]
        lon, lat = feature["geometry"]["coordinates"]
        if not now - 3600 <= timestamp // 1000 <= now:
            continue
        if not (-180 <= lon <= 180 and -90 <= lat <= 90):
            continue
        key = str(feature["mmsi"])
        if key not in reports or timestamp >= reports[key][0]:
            reports[key] = (timestamp, lon, lat)
    return {key: [ms // 1000, lon, lat] for key, (ms, lon, lat) in reports.items()}


def snapshot(metadata, locations, fetched, previous):
    now = int(fetched.timestamp())
    reports = positions(locations, now)
    tracks = {(v["imo"], v["mmsi"]): v["points"] for v in previous}
    vessels = []
    for vessel in identities(metadata):
        point = reports.get(vessel["mmsi"])
        if point is None:
            continue
        history = tracks.get((vessel["imo"], vessel["mmsi"]), [])
        points = {p[0]: p for p in history if now - 86400 <= p[0] <= now}
        points[point[0]] = point
        vessel["points"] = sorted(points.values())[-64:]
        vessels.append(vessel)
    if not vessels:
        raise ValueError("No matching AIS reports in the last hour; snapshot unchanged")
    return {
        "source": SOURCE,
        "fetched": fetched.strftime("%Y-%m-%dT%H:%M:%SZ"),
        "title": "Baltic AIS · Fintraffic / digitraffic.fi · CC BY 4.0",
        "license": "https://creativecommons.org/licenses/by/4.0/",
        "changes": "Joined vessel metadata and locations by MMSI; filtered and sampled reports; converted milliseconds to seconds.",
        "vessels": sorted(vessels, key=lambda v: v["imo"]),
    }


def save(path, data):
    payload = json.dumps(data, separators=(",", ":"), allow_nan=False) + "\n"
    if len(payload) >= 2_000_000:
        raise ValueError("AIS snapshot exceeds size limit")
    path.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=path.parent) as directory:
        temp = Path(directory) / path.name
        temp.write_text(payload, encoding="ascii")
        temp.replace(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=OUTPUT)
    path = parser.parse_args().output
    previous = json.loads(path.read_bytes()) if path.exists() else {}
    history = previous["vessels"] if previous.get("source") == SOURCE else []
    data = snapshot(fetch("vessels"), fetch("locations"), datetime.now(timezone.utc), history)
    save(path, data)
    print(f"{data['fetched']}: {len(data['vessels'])} vessels written to {path}")


if __name__ == "__main__":
    main()
