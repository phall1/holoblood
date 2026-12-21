"""Local operator export: a trusted launcher must fix the policy, inputs and binary.

The unfiltered observatory and data are private to the operator. Distribute
only the generated offline file; never serve it alongside raw snapshots.
"""
import argparse
import hashlib
import json
import os
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory

if __package__:
    from . import access, audit, serve
else:
    import access
    import audit
    import serve


FIELDS = {"ais": "vessels", "registry": "edges", "sanctions": "vessels", "ports": "ports"}


def inputs(directory):
    result = {}
    for name in FIELDS:
        try:
            result[name] = json.loads(serve.read_snapshot(directory / f"{name}.json"))
        except (OSError, ValueError, RecursionError):
            # An unavailable source grants nothing; other grants are independent.
            continue
    return result


def compile_page(directory, docs, binary):
    for key, field in FIELDS.items():
        doc = docs.get(key, {"withheld": True, field: []})
        (directory / f"{key}.json").write_text(json.dumps(doc, allow_nan=False))
    page = directory / "view.html"
    subprocess.run([binary, "observe", "--offline", "--data", directory, "-o", page],
                   check=True, timeout=120, stdout=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
    page.chmod(0o600)
    return page


def export(policy, data, log, output, binary):
    """Audit authorization before atomic no-clobber publication on the same filesystem."""
    identity = access.principal()
    audit.verify(log)
    now = time.time()
    event = {"operator": identity, "at": now, "action": "export"}
    docs = inputs(data)
    allowed = access.authorize(policy, docs, now)
    if not allowed:
        audit.append(log, {**event, "decision": "denied"})
        raise PermissionError("no authorized current sources")
    with TemporaryDirectory(dir=output.parent) as tmp:
        page = compile_page(Path(tmp), allowed, binary)
        digest = hashlib.sha256(page.read_bytes()).hexdigest()
        receipt = audit.append(log, {**event, "decision": "authorized",
                                     "sources": sorted(allowed), "sha256": digest})
        if access.authorize(policy, docs, time.time()) != allowed:
            audit.append(log, {**event, "decision": "expired or changed", "receipt": receipt})
            raise PermissionError("authorization changed during export")
        os.link(page, output)
    return {"receipt": receipt, "sha256": digest, "sources": sorted(allowed)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--audit", type=Path, required=True)
    ops = parser.add_subparsers(dest="action", required=True)
    ops.add_parser("init")
    ops.add_parser("verify")
    create = ops.add_parser("export")
    create.add_argument("--policy", type=Path, required=True)
    create.add_argument("--data", type=Path, required=True)
    create.add_argument("--holo", type=Path, required=True)
    create.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.action == "export":
        return export(args.policy, args.data, args.audit, args.output, args.holo.resolve(strict=True))
    if args.action == "init":
        audit.init(args.audit)
    return audit.verify(args.audit)


if __name__ == "__main__":
    try:
        print(json.dumps(main()))
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        raise SystemExit(str(error)) from error
