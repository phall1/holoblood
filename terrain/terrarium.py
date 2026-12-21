#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.10"
# dependencies = ["pillow==12.2.0"]
# ///
"""Convert one AWS Terrain Tiles XYZ footprint to a holo terrain request."""

import argparse
import io
import json
import math
from pathlib import Path
from urllib.request import urlopen

from PIL import Image

BASE = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium"


def fetch(z, x, y):
    with urlopen(f"{BASE}/{z}/{x}/{y}.png", timeout=25) as response:
        raw = response.read(1_048_577)
    if len(raw) > 1_048_576:
        raise ValueError("oversized Terrarium response")
    with Image.open(io.BytesIO(raw), formats=["PNG"]) as image:
        if image.size != (256, 256) or image.mode not in ("RGB", "RGBA"):
            raise ValueError("unexpected Terrarium image")
        return image.convert("RGBA")


def decode(pixel):
    r, g, b, a = pixel
    if a != 255 or (r, g, b) == (0, 0, 0):
        return None
    return r * 256 + g + b / 256 - 32768


def convert(z, x, y, cells, load=fetch):
    n = 1 << z
    images = {}

    def sample(i, j):
        # Nearest center at a pixel corner: break ties southeast, even on
        # shared edges. Longitude wraps; clamp at the southern Mercator limit.
        tx, px = divmod((256 * x + i) % (256 * n), 256)
        ty, py = divmod(min(256 * y + j, 256 * n - 1), 256)
        if (tx, ty) not in images:
            images[tx, ty] = load(z, tx, ty)
        return decode(images[tx, ty].getpixel((px, py)))

    offsets = range(0, 257, 256 // cells)
    heights = [[sample(i, j) for i in offsets] for j in offsets]
    return {
        "id": f"terrarium:{z}:{x}:{y}",
        "source": " ".join(f"{BASE}/{z}/{a}/{b}.png" for a, b in images),
        "attribution": Path(__file__).with_name("ATTRIBUTION.txt").read_text(encoding="utf8"),
        "datum": "Mapzen source DEM elevations; mixed sources, vertical datum unverified",
        "status": "inferred",
        "lon": [360 * (x + i / 256) / n - 180 for i in offsets],
        "lat": [
            math.degrees(math.atan(math.sinh(math.pi * (1 - 2 * (y + j / 256) / n))))
            for j in offsets
        ],
        "heights_m": heights,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("z", type=int, choices=range(16))
    parser.add_argument("x", type=int)
    parser.add_argument("y", type=int)
    parser.add_argument("--cells", type=int, choices=(4, 8, 16, 32, 64, 128), default=32)
    args = parser.parse_args()
    if not (0 <= args.x < 2**args.z and 0 <= args.y < 2**args.z):
        parser.error("XYZ tile outside zoom level")
    print(json.dumps(convert(args.z, args.x, args.y, args.cells), indent=2))


if __name__ == "__main__":
    main()
