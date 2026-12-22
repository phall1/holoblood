# Local visual evidence

Rank public landscape images or photos of your own objects against a short text
query. The CPU adapter also returns English OCR, object boxes and optional
semantic masks. Use non-personal imagery: no face search, identification or
tracking. Person detections are omitted; filtering is **not** anonymization.
OCR and filenames can contain sensitive text. Review JSON before sharing.

## Run from the repository root

The first two commands need network access. `--research` enables SegFormer for
**noncommercial research or evaluation only**. Omit it throughout for the
other models. `--example` adds a NASA photo for the integration tests.

```sh
uv sync --project perception --locked --no-build --python 3.11
uv run --project perception --locked perception/perceive.py fetch --research --example

uv run --project perception --locked --offline perception/perceive.py doctor --research --example
uv run --project perception --locked --offline perception/perceive.py analyze --research \
  --query 'an airplane flying above snowy mountains' \
  ~/.cache/holorune/perception/dc8.jpg vision/examples/aral/2000.jpg > evidence.json
uv run --project perception --locked --offline perception/test_perceive.py -v
```

Tested on Apple Silicon with CPython 3.11.15. The locked environment occupied
149 MiB and the external cache 181 MiB including the example. Wheel availability
varies by platform. No PyTorch, GPU or separate Tesseract installation was
needed. To run disconnected after setup, `perception/.venv/bin/python` also
works directly. `--cache DIR` overrides the asset directory on each subcommand.
`fetch` replaces missing or invalid files only after SHA-256 verification.
`doctor` verifies hashes and loads all selected engines. `analyze` verifies
again, reads local stills (up to 16 MP and 32,767 pixels per side for OCR),
and prints one JSON document.
Errors return nonzero; no automatic downloads during inference.

## Interpreting `holorune.perception.v1`

`images` is sorted by descending `cosine`. Each record includes the source
path, file SHA-256 and EXIF-oriented `[width,height]`. `xyxy` boxes use
`[left,top,right,bottom]` in oriented pixels from the top left.

* `embedding` is a normalized 512-value CLIP vector from a 224² center crop.
  Its dot product with the normalized text vector gives `cosine`. The query
  must fit 77 tokens including delimiters. Edge details can be lost.
* `words` retains Tesseract word scores ≥60 on its 0–100 scale. Empty output
  can mean text was missed. `detections` retains YOLOS class softmax ≥0.5,
  dropping background, person and unassigned classes. Scores are uncalibrated.
* With `--research`, decode `segmentation.class_ids_png_base64` as a grayscale
  PNG. Each byte is an ADE20K class ID (255 ignored). `classes` maps IDs to
  labels and counts at the native 128² output resolution. Stretch to the
  oriented image using nearest-neighbor for overlays. Counts describe grid
  cells; geographic areas require separate georeferencing and validation.

### Observed offline results

The [NASA/Jim Ross DC-8 photo](https://images.nasa.gov/details/EC98-44444-006)
ranked first (0.288 vs 0.203) for the command above. YOLOS returned `airplane`
at approximately `[114,332,1096,631]`. SegFormer assigned 6,653 cells to
mountain, 3,802 to sky and 1,358 to airplane, but also assigned 272 to sea.
For `satellite image of a lake`, the [NASA Aral Sea image](../vision/README.md#aral-sea-reference)
ranked first (0.318 vs 0.208). OCR read `1960` at `[648,552,680,567]` from
the shoreline annotation; that is **not** the capture year. YOLOS falsely
reported vases on the satellite image even at softmax 0.988. These general
photography models have no validated remote-sensing accuracy. Treat matches
as candidates for inspection. The tests check ordering, OCR, a real detection,
mask contents and corrupt-cache rejection; exact scores can vary by runtime.

## Sources and licensing

[`assets.py`](assets.py) pins full revisions, filenames and SHA-256 digests
for weights, tokenizer, label maps and NASA JPEG. [`uv.lock`](uv.lock) pins
Python dependencies and distribution hashes. No weights are vendored.

| Asset | Source and terms |
| --- | --- |
| English OCR | [tessdata_fast](https://github.com/tesseract-ocr/tessdata_fast/tree/87416418657359cb625c412a48b6e1d6d41c29bd), Apache-2.0 |
| CLIP ViT-B/32 | [Xenova quantized ONNX + tokenizer](https://huggingface.co/Xenova/clip-vit-base-patch32), MIT |
| YOLOS tiny | [Xenova quantized ONNX + COCO labels](https://huggingface.co/Xenova/yolos-tiny), Apache-2.0 |
| SegFormer B0 ADE20K | [Xenova conversion](https://huggingface.co/Xenova/segformer-b0-finetuned-ade-512-512) of [NVIDIA model](https://huggingface.co/nvidia/segformer-b0-finetuned-ade-512-512), marked `other`; apply [NVIDIA SegFormer terms §3.3](https://github.com/NVlabs/SegFormer/blob/master/LICENSE) conservatively. No commercial rights assumed. |
| Examples | U.S. government imagery, NASA/Jim Ross and NASA Earth Observatory, Terra MODIS. See [NASA media guidelines](https://www.nasa.gov/nasa-brand-center/images-and-media/); no endorsement implied. |
