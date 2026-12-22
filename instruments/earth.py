# /// script
# requires-python = ">=3.11"
# dependencies = ["sgp4==2.25"]
# ///
"""Write one offline HoloRune plan to stdout, or refresh public wind data."""

import argparse
import json
import math
import re
import runpy
from collections import defaultdict
from datetime import UTC, datetime
from pathlib import Path

from sgp4 import omm
from sgp4.api import Satrec
from sgp4.io import verify_checksum

HERE = Path(__file__).resolve().parent
DEMO = runpy.run_path(str(HERE.parent / "demo/earth/refresh.py"))
encode, fetch, sample = DEMO["encode"], DEMO["fetch"], DEMO["sample"]

STATIONS = "KSEA,KPDX,KSFO,KLAX,KLAS,KPHX,KSLC,KBOI,KBIL,KDEN,KABQ,KDFW,KIAH,KMSP,KORD,KSTL,KMCI,KMSY,KATL,KMIA,KCLT,KIAD,KJFK,KBOS"
METAR = f"https://aviationweather.gov/api/data/metar?ids={STATIONS}&format=json&hours=6"
WIND_SCALE = 0.005


def plan(camera, start, speed, objects):
    steps = [
        {"op": "view", "input": "atlas"},
        {"op": "timeline", "input": {"time": start, "speed": speed}},
        {"op": "script", "input": f"world.camera({encode(camera)});"},
    ]
    objects["earth"] = {"kind": "globe", "size": 1, "color": "#239abc"}
    for name, entity in objects.items():
        code = f"world.put({encode(name)},JSON.parse({encode(encode(entity))})); return {encode(name)};"
        if len(code) > 256 * 1024:
            raise ValueError(f"{name} exceeds the script limit; reduce sample count")
        steps.append({"op": "script", "input": code})
    if len(steps) > 64:
        raise ValueError("Too many entities for one plan")
    return {"create": True, "steps": steps}


def basis(lon, lat):
    s, c = math.sin(lon), math.cos(lon)
    p, q = math.sin(lat), math.cos(lat)
    return (s * q, p, c * q), (c, 0, -s), (-s * p, q, -c * p)


def point(frame, up, east, north):
    return [round(up * u + east * e + north * n, 6) for u, e, n in zip(*frame)]


def legend(camera, text):
    frame = basis(camera["yaw"], camera["pitch"])
    d = camera["distance"]
    return {
        "kind": "panel",
        "position": point(frame, 1, -0.32 * (d - 1), 0.34 * (d - 1)),
        "color": "#ffd780",
        "label": text,
        "data": {"width": 420},
    }


def footprint(xyz, elevation):
    x, y, z = xyz
    radius = math.hypot(*xyz)
    if not radius > 1:
        raise ValueError("Satellite must be above the spherical Earth")
    frame = basis(math.atan2(x, z), math.atan2(y, math.hypot(x, z)))
    angle = math.acos(math.cos(elevation) / radius) - elevation
    # Small display lift keeps chords clear of the globe.
    h, r = 1.005 * math.cos(angle), 1.005 * math.sin(angle)
    return [
        point(frame, h, r * math.cos(t), r * math.sin(t))
        for t in map(math.radians, range(0, 361, 10))
    ]


def tle_satellite(a, b):
    if not (
        isinstance(a, str)
        and isinstance(b, str)
        and a.startswith("1 ")
        and b.startswith("2 ")
        and a[2:7] == b[2:7]
        and len(a) == len(b) == 69
        and a[-1].isdigit()
        and b[-1].isdigit()
    ):
        raise ValueError("Expected a matching TLE pair with checksums")
    verify_checksum(a, b)
    return Satrec.twoline2rv(a, b)


def satellite(fields):
    if isinstance(fields, list):
        a, b = fields
        return tle_satellite(a, b)
    if not isinstance(fields, dict) or not isinstance(fields.get("EPOCH"), str):
        raise TypeError("Expected an OMM object with an ISO EPOCH")
    for key, expected in {
        "CENTER_NAME": "EARTH",
        "REF_FRAME": "TEME",
        "TIME_SYSTEM": "UTC",
        "MEAN_ELEMENT_THEORY": "SGP4",
    }.items():
        if fields.get(key, expected) != expected:
            raise ValueError(f"Expected {key}={expected}")
    sat = Satrec()
    epoch = datetime.fromisoformat(fields["EPOCH"])
    if epoch.utcoffset() is not None:
        epoch = epoch.astimezone(UTC).replace(tzinfo=None)
    omm.initialize(sat, dict(fields, EPOCH=epoch.isoformat(timespec="microseconds")))
    return sat


def elements(path):
    if path is None:
        text = (HERE.parent / "demo/earth/orbits.js").read_text()
        for row in json.loads(
            re.search(r"^const tracks = (.+);$", text, re.MULTILINE)[1]
        ):
            yield row["data"]["elements"], row["source"], row["data"]["retrieved_at"]
        return
    text = path.read_text().strip()
    if text.startswith(("{", "[")):
        rows = json.loads(text)
        for row in rows if isinstance(rows, list) else [rows]:
            yield row, path.name, None
    else:
        lines = text.splitlines()
        if len(lines) not in (2, 3):
            raise ValueError("Expected one TLE with optional name")
        yield lines[-2:], path.name, None


def orbit(args):
    if (
        not 0 <= args.elevation < 90
        or not 2 <= args.count <= 120
        or not 1 <= args.step <= 60
    ):
        raise ValueError(
            "Require elevation [0,90), count 2..120 and step 1..60 seconds"
        )
    for fields, source, retrieved in elements(args.file):
        sat = satellite(fields)
        if args.norad is None or sat.satnum == args.norad:
            break
    else:
        raise ValueError("No matching elements")
    epoch = round((sat.jdsatepoch - 2440587.5 + sat.jdsatepochF) * 86400)
    start = args.start if args.start is not None else retrieved or epoch
    samples = [sample(sat, start + i * args.step) for i in range(args.count)]
    frames = [
        {"time": t, "points": footprint(xyz, math.radians(args.elevation))}
        for t, *xyz in samples
    ]
    _, x, y, z = samples[0]
    camera = {
        "yaw": math.atan2(x, z),
        "pitch": math.atan2(y, math.hypot(x, z)),
        "distance": max(3.6, 1.5 * math.hypot(x, y, z)),
        "target": [0, 0, 0],
    }
    meta = {"status": "predicted", "source": source, "color": "#ffd780"}
    track = dict(
        **meta,
        kind="track",
        size=5,
        label=f"NORAD {sat.satnum} / SGP4",
        data={
            "samples": samples,
            "elements": fields,
            "retrieved_at": retrieved,
            "model": "SGP4 WGS72 / GMST UTC / 6371 km",
            "trail": 900,
        },
    )
    ring = dict(
        **meta,
        kind="path",
        data={
            "points": frames[0]["points"],
            "keyframes": frames,
            "min_elevation_deg": args.elevation,
            "display_radius": 1.005,
            "norad": sat.satnum,
        },
    )
    return plan(
        camera,
        start,
        60,
        {
            f"orbit.{sat.satnum}": track,
            f"coverage.{sat.satnum}": ring,
            "legend": legend(camera, f"LOS model | el >= {args.elevation:g} deg"),
        },
    )


def refresh():
    retrieved, rows = fetch(METAR)
    keys = ("icaoId", "obsTime", "lat", "lon", "wdir", "wspd")
    reports = [
        {k: r.get(k) for k in keys} for r in rows if r["icaoId"] in STATIONS.split(",")
    ]
    if not reports:
        raise ValueError("No station data")
    return {"source": METAR, "retrieved_at": retrieved, "reports": reports}


def arrow(frame, direction, speed):
    # Meteorological wind direction is FROM true north, clockwise.
    if not (
        isinstance(direction, (float, int))
        and 0 < direction <= 360
        and isinstance(speed, (float, int))
        and 0 < speed <= 300
    ):
        return [[0, 0, 0]] * 9
    angle = math.radians(direction)
    u, v = -math.sin(angle) * speed * WIND_SCALE, -math.cos(angle) * speed * WIND_SCALE
    shape = [
        (0, -0.05),
        (0, 0.05),
        (0.7, 0.05),
        (0, -0.05),
        (0.7, 0.05),
        (0.7, -0.05),
        (0.65, -0.18),
        (0.65, 0.18),
        (1, 0),
    ]
    return [point(frame, 0, a * u - b * v, a * v + b * u) for a, b in shape]


def station_reports(snapshot):
    stations = defaultdict(dict)
    for r in snapshot["reports"]:
        if not re.fullmatch("[A-Z0-9]{4}", r["icaoId"]) or not (
            -90 <= r["lat"] <= 90
            and -180 <= r["lon"] <= 180
            and 0 < r["obsTime"] <= snapshot["retrieved_at"]
        ):
            raise ValueError("Invalid METAR station, coordinates or observation time")
        stations[r["icaoId"]][r["obsTime"]] = r
    return stations


def wind_keys(frame, rows, times):
    empty = arrow(frame, None, None)
    keys = {times[0] - 1: empty}
    for t, following in zip(times, times[1:] + [math.inf]):
        keys[t] = arrow(frame, rows[t]["wdir"], rows[t]["wspd"])
        if following > t + 5400:
            keys[t + 5400] = empty
    if all(p == empty for p in keys.values()):
        return []
    return [{"time": t, "points": p, "ease": "step"} for t, p in sorted(keys.items())]


def wind(snapshot):
    camera = {
        "yaw": math.radians(-97),
        "pitch": math.radians(38),
        "distance": 2.15,
        "target": [0, 0, 0],
    }
    objects = {"legend": legend(camera, "Downwind | 10 kt = 0.05 R")}
    starts = []
    for code, rows in sorted(station_reports(snapshot).items()):
        times = sorted(rows)
        r = rows[times[0]]
        frame = basis(math.radians(r["lon"]), math.radians(r["lat"]))
        frames = wind_keys(frame, rows, times)
        if len(times) < 2 or not frames:
            continue
        starts.append(times[0])
        objects["wind." + code] = {
            "kind": "mesh",
            "color": "#ffd780",
            "position": point(frame, 1.008, 0, 0),
            "status": "observed",
            "source": snapshot["source"],
            "data": {
                "points": frames[0]["points"],
                "keyframes": frames,
                "reports": [rows[t] for t in times],
                "retrieved_at": snapshot["retrieved_at"],
                "radius_per_knot": WIND_SCALE,
            },
        }
    if not starts:
        raise ValueError("No station wind history")
    return plan(camera, max(starts), 300, objects)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    o = commands.add_parser(
        "orbit", help="one SGP4 prediction and line-of-sight boundary"
    )
    o.add_argument(
        "file", nargs="?", type=Path, help="TLE or GP JSON; default demo/earth"
    )
    o.add_argument("--norad", type=int, help="catalog number; default first record")
    o.add_argument(
        "--start", type=int, help="Unix UTC seconds; default retrieval or rounded epoch"
    )
    o.add_argument("--count", type=int, default=101)
    o.add_argument("--step", type=int, default=60, help="seconds")
    o.add_argument(
        "--elevation", type=float, default=10, help="minimum degrees above horizon"
    )
    w = commands.add_parser("wind", help="station wind vectors")
    w.add_argument("file", nargs="?", type=Path, default=HERE / "wind.json")
    commands.add_parser("refresh", help="download NOAA wind snapshot to stdout")
    args = parser.parse_args()
    try:
        if args.command == "orbit":
            result = orbit(args)
        elif args.command == "wind":
            result = wind(json.loads(args.file.read_text()))
        else:
            result = refresh()
        print(encode(result))
    except (OSError, ValueError, TypeError, KeyError, OverflowError) as exc:
        parser.error(str(exc))
