"""Run with uv run --project vision --locked vision/cli.py."""

import argparse
import hashlib
import json
import os
import re
import sys
from pathlib import Path
from tempfile import NamedTemporaryFile, TemporaryDirectory
from zipfile import BadZipFile

os.environ.setdefault("OPENCV_IO_MAX_IMAGE_PIXELS", "12000000")

import cv2 as cv
import numpy as np

from analysis import (
    MIN_OVERLAP,
    Features,
    align,
    classify,
    extract,
    overlay,
    register_pair,
)


def check_opacity(encoded, path):
    # Check at native depth before IMREAD_COLOR strips alpha and applies EXIF.
    native = cv.imdecode(encoded, cv.IMREAD_UNCHANGED)
    if native is None:
        raise ValueError(f"unreadable image: {path}")
    if native.ndim == 3 and native.shape[2] in (2, 4):
        opaque = np.iinfo(native.dtype).max if native.dtype.kind == "u" else 1.0
        if not np.all(native[:, :, -1] == opaque):
            raise ValueError(f"nonopaque alpha is unsupported: {path}")


def load(path):
    if not path.is_file() or path.stat().st_size > 64 * 1024**2:
        raise ValueError(f"expected a local image up to 64 MiB: {path}")
    raw = path.read_bytes()
    encoded = np.frombuffer(raw, np.uint8)
    check_opacity(encoded, path)
    image = cv.imdecode(encoded, cv.IMREAD_COLOR)
    if image is None or min(image.shape[:2]) < 32:
        raise ValueError(f"unreadable image or dimension below 32 px: {path}")
    return image, {
        "name": path.name,
        "sha256": hashlib.sha256(raw).hexdigest(),
        "width": image.shape[1],
        "height": image.shape[0],
    }


def register(args):
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,63}", args.id):
        raise ValueError("invalid reference id")
    image, source = load(args.image)
    features = extract(image)
    if len(features.points) < 12:
        raise ValueError("insufficient reference features")
    args.registry.mkdir(parents=True, exist_ok=True)
    with NamedTemporaryFile(dir=args.registry) as tmp:
        np.savez_compressed(
            tmp,
            source=json.dumps(source),
            points=features.points,
            descriptors=features.descriptors,
        )
        tmp.flush()
        os.link(tmp.name, args.registry / f"{args.id}.npz")
    return {
        "status": "registered",
        "id": args.id,
        "source": source,
        "features": len(features.points),
    }


def rank(query, path):
    with np.load(path, allow_pickle=False) as data:
        source = json.loads(str(data["source"]))
        reference = Features(
            (source["width"], source["height"]), data["points"], data["descriptors"]
        )
    return dict(id=path.stem, source=source, **register_pair(query, reference))


def match(args):
    image, source = load(args.image)
    query = extract(image)
    ranked = [rank(query, path) for path in sorted(args.registry.glob("*.npz"))]
    if not ranked:
        raise ValueError("no registered references")
    ranked.sort(key=lambda row: (row["accepted"], row["score"]), reverse=True)
    best = ranked[0]["id"] if ranked[0]["accepted"] else None
    return {
        "status": "matched" if best else "rejected",
        "best": best,
        "source": source,
        "references": ranked,
    }


def write_result(out, report, images):
    out.parent.mkdir(parents=True, exist_ok=True)
    report["products"] = {}
    with TemporaryDirectory(dir=out.parent) as staging:
        for name, image in images.items():
            path = Path(staging) / name
            if not cv.imwrite(str(path), image):
                raise OSError(f"failed to write {name}")
            report["products"][name] = hashlib.sha256(path.read_bytes()).hexdigest()
        (Path(staging) / "report.json").write_text(
            json.dumps(report, allow_nan=False, indent=2) + "\n"
        )
        os.rename(staging, out)


def compare(args):
    if args.out.exists() and any(args.out.iterdir()):
        raise ValueError("use a new or empty output directory")
    before, first = load(args.before)
    after, second = load(args.after)
    diag = register_pair(extract(after), extract(before))
    report = {
        "schema_version": 1,
        "status": "rejected",
        "width": first["width"],
        "height": first["height"],
        "sources": {"before": first, "after": second},
        "registration": diag,
        "change": None,
    }
    images = {}
    if diag["accepted"]:
        aligned, valid = align(before, after, np.asarray(diag["homography"]))
        diag["overlap_fraction"] = float(valid.mean())
        if diag["overlap_fraction"] < MIN_OVERLAP:
            diag["accepted"] = False
            diag["reasons"].append("measured overlap below 25%")
            write_result(args.out, report, {})
            return report
        classes, residual, metrics = classify(before, aligned, valid)
        report.update(status="ok", change=metrics)
        images = {
            "before.png": before,
            "after.png": aligned,
            "change.png": overlay(aligned, classes),
            "classes.png": classes,
            "overlap.png": np.uint8(valid) * 255,
            "residual.png": residual,
        }
    write_result(args.out, report, images)
    return report


def main():
    parser = argparse.ArgumentParser(
        description="Compare authorized local scene imagery"
    )
    commands = parser.add_subparsers(required=True)
    add = commands.add_parser("register")
    add.add_argument(
        "--authorized",
        action="store_true",
        required=True,
        help="confirm permission to register this reference",
    )
    add.add_argument("--id", required=True)
    for command, action in [(add, register), (commands.add_parser("match"), match)]:
        command.add_argument("image", type=Path)
        command.add_argument("--registry", required=True, type=Path)
        command.set_defaults(run=action)
    pair = commands.add_parser("compare")
    pair.add_argument("before", type=Path)
    pair.add_argument("after", type=Path)
    pair.add_argument("--out", type=Path, required=True)
    pair.set_defaults(run=compare)
    args = parser.parse_args()
    cv.setNumThreads(1)
    try:
        result = args.run(args)
        print(json.dumps({"schema_version": 1, **result}, allow_nan=False))
        return int(result["status"] == "rejected")
    except (OSError, ValueError, cv.error, KeyError, BadZipFile, EOFError) as exc:
        print(json.dumps({"status": "error", "error": str(exc)}), file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
