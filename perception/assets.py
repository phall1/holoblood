"""Explicit downloads only. Each fixed filename has one source and content digest."""

import hashlib
import tempfile
from pathlib import Path

import requests

CACHE = Path.home() / ".cache" / "holorune" / "perception"
CLIP = "https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/6b7c523703ae26e39be4b03774966f8571c7f523/"
YOLOS = "https://huggingface.co/Xenova/yolos-tiny/resolve/4c9a10a995f309a4183e74e0f5e9963418e7462d/"
SEG = "https://huggingface.co/Xenova/segformer-b0-finetuned-ade-512-512/resolve/d3e5499fa8701ff0453ca940a8dfeae39b2f1504/"
MODEL = "onnx/model_quantized.onnx"
PINS = {
    "eng.traineddata": (
        "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/87416418657359cb625c412a48b6e1d6d41c29bd/eng.traineddata",
        "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2",
    ),
    "clip.onnx": (
        CLIP + MODEL,
        "0898a3facfdb27f0a041e57649b4989cfd094e4a0040d6ae75ed69917dfc7328",
    ),
    "tokenizer.json": (
        CLIP + "tokenizer.json",
        "f7f3b7af117d467b58374797691a6438d3e6b9e9cef800dfd5dced7f697a90cd",
    ),
    "yolos.onnx": (
        YOLOS + MODEL,
        "82b5c1de8aaaffd763c67d67b09b742a1c53628acfee3077af3fa59233e86b6b",
    ),
    "yolos.json": (
        YOLOS + "config.json",
        "ce8640ba6bd97a7b36ccf2d0dba9a6ac233211e2dc0c5dc4c63d922e80338c08",
    ),
    "segformer.onnx": (
        SEG + MODEL,
        "9a98d6daf3d926869ab8cc4c2ed7374a2bc23b889bb7ca3b0915d15e3c4756bb",
    ),
    "segformer.json": (
        SEG + "config.json",
        "435799652b2b64c3e422dea20fed4c59651dae9f0e291fd885e9e067fee0ce2a",
    ),
    "dc8.jpg": (
        "https://images-assets.nasa.gov/image/EC98-44444-006/EC98-44444-006~medium.jpg",
        "a30f5d43447fd31eabbea3a4e5422ccd6b9b4bdd40b838f4ca2558ec96db28cd",
    ),
}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def status(path):
    if not path.is_file():
        return "missing"
    return "ok" if digest(path) == PINS[path.name][1] else "sha256 mismatch"


def fetch(path):
    if status(path) == "ok":
        return
    url, expected = PINS[path.name]
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=path.parent) as folder:
        staged = Path(folder) / path.name
        with (
            requests.get(url, stream=True, timeout=60) as response,
            staged.open("wb") as out,
        ):
            response.raise_for_status()
            for chunk in response.iter_content(1024 * 1024):
                out.write(chunk)
                if out.tell() > 160_000_000:
                    raise ValueError(f"{path.name}: download too large")
        if digest(staged) != expected:
            raise ValueError(f"{path.name}: downloaded sha256 mismatch")
        staged.replace(path)
