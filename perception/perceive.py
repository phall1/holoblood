"""Local evidence for public landscapes and objects. Only `fetch` uses the network."""

import argparse
import base64
import io
import json
import sys
from contextlib import contextmanager
from importlib.metadata import version
from pathlib import Path

import numpy as np
import onnxruntime as ort
import tesserocr
from assets import CACHE, PINS, digest, fetch, status
from PIL import Image, ImageOps
from tokenizers import Tokenizer


def pixels(image, mean=(0.485, 0.456, 0.406), std=(0.229, 0.224, 0.225)):
    x = np.asarray(image, np.float32) / 255
    x = (x - np.array(mean, np.float32)) / np.array(std, np.float32)
    return np.ascontiguousarray(x.transpose(2, 0, 1)[None])


def words(api, image):
    api.SetImage(image)
    api.Recognize()
    iterator = api.GetIterator()
    level = tesserocr.RIL.WORD
    results = []
    while iterator and not iterator.Empty(level):
        text = iterator.GetUTF8Text(level)
        if text and text.strip() and iterator.Confidence(level) >= 60:
            results.append(
                {
                    "text": text,
                    "xyxy": iterator.BoundingBox(level),
                    "tesseract_score": iterator.Confidence(level),
                }
            )
        if not iterator.Next(level):
            break
    return results


def detect(model, labels, image):
    w, h = image.size
    scale = min(512 / min(w, h), 1333 / max(w, h))
    size = tuple(max(16, round(n * scale / 16) * 16) for n in (w, h))
    x = pixels(image.resize(size, Image.Resampling.BILINEAR))
    logits, boxes = model.run(["logits", "pred_boxes"], {"pixel_values": x})
    weights = np.exp(logits[0] - logits[0].max(axis=1, keepdims=True))
    scores = weights / weights.sum(axis=1, keepdims=True)
    results = []
    for row, (cx, cy, bw, bh) in zip(scores, boxes[0], strict=True):
        label = labels.get(str(row.argmax()))
        if row.max() < 0.5 or label in (None, "N/A", "person"):
            continue
        bounds = [cx - bw / 2, cy - bh / 2, cx + bw / 2, cy + bh / 2]
        box = np.clip(bounds, 0, 1) * [w, h, w, h]
        results.append(
            {"label": label, "xyxy": box.tolist(), "softmax": float(row.max())}
        )
    return sorted(results, key=lambda obj: -obj["softmax"])


def segment(model, labels, image):
    x = pixels(image.resize((512, 512), Image.Resampling.BILINEAR))
    logits = model.run(["logits"], {"pixel_values": x})[0]
    mask = logits[0].argmax(axis=0).astype(np.uint8)
    mask[mask == 12] = 255  # omit ADE20K person
    ids, counts = np.unique(mask, return_counts=True)
    classes = [
        {"id": int(i), "label": labels.get(str(i), "ignored"), "cells": int(count)}
        for i, count in zip(ids, counts, strict=True)
    ]
    png = io.BytesIO()
    Image.fromarray(mask).save(png, format="PNG")
    return {
        "classes": classes,
        "size": list(mask.shape[::-1]),
        "class_ids_png_base64": base64.b64encode(png.getvalue()).decode(),
    }


def embed(model, tokens, image):
    crop = ImageOps.fit(image, (224, 224), method=Image.Resampling.BICUBIC)
    x = pixels(
        crop, (0.48145466, 0.4578275, 0.40821073), (0.26862954, 0.26130258, 0.27577711)
    )
    text, visual = model.run(
        ["text_embeds", "image_embeds"],
        {
            "pixel_values": x,
            "input_ids": np.array([tokens.ids], np.int64),
            "attention_mask": np.array([tokens.attention_mask], np.int64),
        },
    )
    vector = visual[0] / np.linalg.norm(visual[0])
    return vector.tolist(), float(vector @ (text[0] / np.linalg.norm(text[0])))


def session(path):
    options = ort.SessionOptions()
    options.intra_op_num_threads = 4
    return ort.InferenceSession(str(path), options, providers=["CPUExecutionProvider"])


@contextmanager
def engines(cache, research, query):
    tokenizer = Tokenizer.from_file(str(cache / "tokenizer.json"))
    tokens = tokenizer.encode(query)
    if not query.strip() or len(tokens.ids) > 77:
        raise ValueError(
            "CLIP query must be nonempty and fit 77 tokens including delimiters"
        )
    models = {}
    for key in ["yolos"] + (["segformer"] if research else []):
        labels = json.loads((cache / f"{key}.json").read_text())["id2label"]
        models[key] = (session(cache / f"{key}.onnx"), labels)
    models["clip"] = (session(cache / "clip.onnx"), tokens)
    with tesserocr.PyTessBaseAPI(
        path=str(cache), lang="eng", psm=tesserocr.PSM.AUTO
    ) as api:
        yield models, api


def analyze(path, models, api):
    with Image.open(path) as source:
        if (
            source.width * source.height > 16_000_000
            or max(source.size) > 32767  # Tesseract uses signed 16-bit coordinates
            or getattr(source, "n_frames", 1) != 1
        ):
            raise ValueError(
                f"{path}: supply one still frame up to 16 megapixels and 32767 pixels per side"
            )
        # Keep JPEG format for Tesseract's Pillow bridge when no rotation is needed.
        image = source
        if source.mode != "RGB" or source.getexif().get(274, 1) != 1:
            image = ImageOps.exif_transpose(source).convert("RGB")
        text = words(api, image)
        image.load()
    embedding, score = embed(*models["clip"], image)
    result = {
        "path": str(path),
        "sha256": digest(path),
        "size": image.size,
        "words": text,
        "detections": detect(*models["yolos"], image),
        "embedding": embedding,
        "cosine": score,
    }
    if "segformer" in models:
        result["segmentation"] = segment(*models["segformer"], image)
    return result


def verify_assets(args):
    names = [name for name in PINS if args.research or not name.startswith("segformer")]
    if args.command == "analyze" or not args.example:
        names.remove("dc8.jpg")
    if args.command == "fetch":
        for name in names:
            fetch(args.cache / name)
    checks = {name: status(args.cache / name) for name in names}
    if any(value != "ok" for value in checks.values()):
        raise ValueError(f"{args.cache}: {checks}; run fetch with matching flags")
    return {name: PINS[name][1] for name in names}


def run(args):
    info = {
        "assets_sha256": verify_assets(args),
        "versions": {
            p: version(p)
            for p in ("pillow", "numpy", "onnxruntime", "tesserocr", "tokenizers")
        },
        "ocr_engine": tesserocr.tesseract_version().splitlines()[0],
    }
    if args.command == "fetch":
        return info
    with engines(args.cache, args.research, args.query) as (models, api):
        if args.command == "doctor":
            return {
                **info,
                "cache": str(args.cache),
                "loaded": sorted(models) + ["eng"],
            }
        images = [analyze(path, models, api) for path in args.images]
        return {
            **info,
            "schema": "holorune.perception.v1",
            "query": args.query,
            "images": sorted(images, key=lambda record: -record["cosine"]),
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True, dest="command")
    for name in ("fetch", "doctor", "analyze"):
        cmd = commands.add_parser(name)
        cmd.add_argument("--cache", type=Path, default=CACHE)
        cmd.add_argument(
            "--research",
            action="store_true",
            help="include SegFormer (noncommercial research/evaluation only)",
        )
        if name == "analyze":
            cmd.add_argument("--query", required=True)
            cmd.add_argument("images", nargs="+", type=Path)
        else:
            cmd.set_defaults(query="landscape")
            cmd.add_argument(
                "--example", action="store_true", help="include NASA DC-8 photo"
            )
    args = parser.parse_args()
    try:
        print(json.dumps(run(args), allow_nan=False))
    except (OSError, RuntimeError, ValueError, Image.DecompressionBombError) as error:
        print(
            f"perceive {args.command}: {type(error).__name__}: {error}", file=sys.stderr
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
