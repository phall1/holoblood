#!/usr/bin/env python3
"""Counts how often `Math.*` in a program differs between two `holo` builds, bit for bit.

    parity/maths.py REFERENCE CANDIDATE
"""
import json, math, pathlib, struct, subprocess, sys, tempfile

ONE = "sin cos tan asin acos atan sinh cosh tanh asinh acosh atanh exp expm1 log log1p log2 log10 sqrt cbrt".split()
TWO = "pow atan2 hypot".split()
RANGE = {"asin": (-1, 1), "acos": (-1, 1), "atanh": (-1, 1), "acosh": (1, 100), "log": (0, 1000), "log2": (0, 1000),
         "log10": (0, 1000), "log1p": (-1, 100), "sqrt": (0, 1e6), "exp": (-20, 20), "expm1": (-20, 20),
         "sinh": (-20, 20), "cosh": (-20, 20)}
COUNT = 4000


def program(name):
    lo, hi = RANGE.get(name, (-100, 100))
    second = ", (g() * 6 - 3)" if name in TWO else ""
    first = "g() * 50" if name == "pow" else f"{lo} + g() * {hi - lo}"
    # A linear congruential generator in exact integers, so both builds see the same inputs.
    return (f"let s = 12345; const g = () => (s = (s * 1103515245 + 12345) % 2147483648) / 2147483648;"
            f"const out = []; for (let i = 0; i < {COUNT}; i++) out.push(Math.{name}({first}{second})); return out")


def values(binary, root, name):
    p = subprocess.run([binary, "--root", root, "script", "-", "--dry-run"], input=program(name).encode(), capture_output=True, timeout=60)
    if p.returncode:
        return p.stderr.decode().strip()
    return [math.nan if x is None else float(x) for x in json.loads(p.stdout)["result"]]


def ordinal(x):
    n = struct.unpack("<q", struct.pack("<d", x))[0]
    return n if n >= 0 else -(n & 0x7FFF_FFFF_FFFF_FFFF)


def main():
    reference, candidate = sys.argv[1:3]
    report = {}
    with tempfile.TemporaryDirectory() as tmp:
        root = str(pathlib.Path(tmp) / "r")
        subprocess.run([reference, "--root", root, "open"], check=True, capture_output=True)
        for name in ONE + TWO:
            want, got = values(reference, root, name), values(candidate, root, name)
            if isinstance(want, str) or isinstance(got, str):
                report[name] = {"reference": want[:120], "candidate": got[:120]}
                continue
            gaps = [abs(ordinal(a) - ordinal(b)) for a, b in zip(want, got) if not (math.isnan(a) and math.isnan(b))]
            off = [g for g in gaps if g]
            report[name] = {"differ": len(off), "percent": round(100 * len(off) / COUNT, 2), "worst_ulp": max(off, default=0)}
    for name, row in report.items():
        print(f"{name:6}", json.dumps(row))


main()
