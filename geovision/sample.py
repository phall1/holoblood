"""Write a synthetic view with explicit controls; optionally crop an NPS photo."""

import hashlib
import json
import sys
from pathlib import Path

import cv2 as cv
import numpy as np
from geo import enu, reference, terrain_edges


def write(path, data):
    path.write_text(json.dumps(data, indent=2) + "\n")


def candidates(station, calibration, pitch, headings, size, tolerance):
    return {
        "size": size,
        "tolerance_px": tolerance,
        "references": [
            {
                "id": f"yaw-{yaw}",
                "station": station,
                "angles_deg": [yaw, pitch],
                "intrinsics": calibration,
            }
            for yaw in headings
        ],
    }


def sample(folder):
    tile = json.loads(
        (Path(__file__).resolve().parent.parent / "terrain/rainier.json").read_text()
    )
    station = [-121.816, 46.70, 1800]
    config = candidates(station, [1250, 400, 240], 0, [0, 6, -6], [800, 480], 3)
    rows = reference(terrain_edges(tile), 800, config["references"][0])
    image = np.where(
        (np.arange(480)[:, None] < rows)[..., None], [240, 180, 120], [70, 95, 60]
    ).astype(np.uint8)
    # Independent level, north-facing projection of map vertices as virtual targets.
    controls = []
    for i, j in [
        (8, 3),
        (6, 5),
        (7, 4),
        (7, 3),
        (6, 3),
        (6, 4),
        (8, 5),
        (5, 6),
        (8, 4),
        (7, 5),
    ]:
        point = [tile["lon"][j], tile["lat"][i], tile["heights_m"][i][j]]
        east, north, up = enu(np.array(point), station)
        u, v = round(400 + 1250 * east / north), round(240 - 1250 * up / north)
        controls.append([*point, u, v])
    write(
        folder / "controls.json",
        {
            "size": [800, 480],
            "tolerance_px": 2,
            "origin": [*station[:2], 0],
            "intrinsics": [1250, 1250, 400, 240],
            "fit": controls[:-2],
            "holdout": controls[-2:],
        },
    )
    write(folder / "views.json", config)
    cv.imwrite(str(folder / "view.png"), image)
    for *_, u, v in controls:
        cv.circle(image, (u, v), 2, (255, 255, 255), -1)
    cv.imwrite(str(folder / "targets.png"), image)


def nps(path, folder):
    data = path.read_bytes()
    if (
        hashlib.sha256(data).hexdigest()
        != "07c6be36f0670a8d0cb11c8dbee5ee05b0bf0147243c3fab8554cb492b59c352"
    ):
        raise ValueError("unexpected NPS composite")
    image = cv.imdecode(np.frombuffer(data, np.uint8), cv.IMREAD_COLOR)
    cv.imwrite(str(folder / "crop.png"), image[:65, 80:166])
    write(
        folder / "paradise.json",
        candidates(
            [-121.735, 46.786, 1650],
            [300, 50, 70],
            11,
            [340, 348, 349, 355],
            [86, 65],
            4,
        ),
    )


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    folder.mkdir(parents=True, exist_ok=False)
    sample(folder)
    if len(sys.argv) > 2:
        nps(Path(sys.argv[2]), folder)
