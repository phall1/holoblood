"""Rebuild the offline basemap from public-domain Natural Earth 1:50m land."""
import hashlib
import json
from pathlib import Path
from urllib.request import urlopen

SOURCE = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/v5.1.2/geojson/ne_50m_land.geojson"
SHA256 = "e874b27a51d146452be360cafb3cc50c86001074a67d534113e6534682f9826b"


def convert(data):
    if hashlib.sha256(data).hexdigest() != SHA256:
        raise ValueError("Natural Earth archive changed")
    polygons = []
    for feature in json.loads(data)["features"]:
        geometry = feature["geometry"]
        coords = geometry["coordinates"]
        polygons.extend([coords] if geometry["type"] == "Polygon" else coords)
    return [[[[round(x, 4), round(y, 4)] for x, y in ring] for ring in poly] for poly in polygons]


if __name__ == "__main__":
    with urlopen(SOURCE, timeout=30) as stream:
        land = convert(stream.read())
    Path(__file__).with_name("coast.json").write_text(json.dumps(land, separators=(",", ":")) + "\n")
