"""Build the port layer with `python3 maritime/ports.py` (stdlib only).

National Geospatial-Intelligence Agency, World Port Index (Pub 150):
https://msi.nga.mil/Publications/WPI
US federal government work, public domain in the US under 17 USC 105:
https://www.law.cornell.edu/uscode/text/17/105

The datasets/world-port-index mirror preserves NGA's UpdatedPub150.csv.gz.
`fetched` is the Internet Archive's UTC capture time for that file, so
rebuilding from the pinned mirror is deterministic. Locations include
terminals and inland ports; these points are for display, not navigation.
"""

import argparse
import csv
import gzip
import hashlib
import io
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.request import urlopen


SOURCE = (
    "https://raw.githubusercontent.com/datasets/world-port-index/"
    "abe663bc81147d5c78b68eb5d3619316cccdf590/archive/UpdatedPub150.csv.gz"
)
SHA256 = "b913769eea4be47ed99c880c7bcbe10ce7fae7ef6117e17393230b2cddc15db1"
OUTPUT = Path(__file__).parent / "data" / "ports.json"


def ports_from_archive(data):
    if hashlib.sha256(data).hexdigest() != SHA256:
        raise ValueError("Unexpected World Port Index archive checksum")
    text = gzip.decompress(data).decode("utf-8-sig")
    ports = {}
    for row in csv.DictReader(io.StringIO(text)):
        number = row["World Port Index Number"].removesuffix(".0")
        name = row["Main Port Name"].strip()
        country = row["Country Code"].strip()  # NGA supplies full country names.
        lon = round(float(row["Longitude"]), 6)
        lat = round(float(row["Latitude"]), 6)
        if not (name and country and -180 <= lon <= 180 and -90 <= lat <= 90):
            raise ValueError(f"Invalid port: WPI {number}")

        # WPI 400 has two spellings at the same point. WPI 46135 is
        # shared by two different Nigerian ports; qualify both by UN/LOCODE.
        if number == "400" and name == "Seydhisfjordhur":
            continue
        key = f"WPI-{number}"
        if number == "46135":
            key += "-" + row["UN/LOCODE"].replace(" ", "")
        if key in ports:
            raise ValueError(f"Duplicate port: {key}")
        ports[key] = dict(id=key, name=name, country=country, lon=lon, lat=lat)
    return sorted(ports.values(), key=lambda p: (p["country"], p["name"], p["id"]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("-o", "--output", type=Path, default=OUTPUT)
    args = parser.parse_args()
    with urlopen(SOURCE, timeout=30) as response:
        ports = ports_from_archive(response.read())
    snapshot = {
        "title": "National Geospatial-Intelligence Agency, World Port Index (Pub 150)",
        "source": SOURCE,
        "fetched": "2026-09-29T23:24:08Z",
        "ports": ports,
    }
    text = json.dumps(snapshot, ensure_ascii=False, separators=(",", ":"), allow_nan=False)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    # serve.py can read the previous snapshot while a refresh is running.
    with TemporaryDirectory(dir=args.output.parent) as directory:
        staged = Path(directory) / args.output.name
        staged.write_text(text + "\n", encoding="utf-8")
        staged.replace(args.output)
    print(f"Wrote {len(ports)} ports to {args.output}")


if __name__ == "__main__":
    main()
