"""Composed pages carry the browser engine, which is each build's own. This takes it out of a page, a
report of its size or an MCP reply, so all that surrounds it can be compared byte for byte."""
import base64, json, pathlib, re

ROOT = pathlib.Path(__file__).resolve().parent.parent


def parts(folder):
    if not (folder / "holorune_bg.wasm").exists():
        raise SystemExit(f"{folder} has no browser engine: run tools/rust-reference")
    return (folder / "holorune.js").read_bytes(), base64.b64encode((folder / "holorune_bg.wasm").read_bytes())


OURS, RUST = parts(ROOT / "site"), parts(ROOT / "build/rust")


def without_engine(data, rust):
    """`data` without the engine of the Rust build or of this one. A page's `bytes` drop by its size."""
    script, wasm = RUST if rust else OURS
    quoted = json.dumps(script.decode(), ensure_ascii=False).encode()[1:-1]
    for text in (script, quoted):
        data = data.replace(text, b"ENGINE")
    data = data.replace(wasm, b"WASM")
    size = len(script) + len(wasm)
    return re.sub(rb'"bytes":(\d+)(?=[^{}]*\.html")', lambda m: b'"bytes":%d' % (int(m[1]) - size), data)
