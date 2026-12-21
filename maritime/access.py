"""Scope a trusted local export to the invoking POSIX account.

Example UTF-8 policy (replace uid numbers with `id -u`):
{"operators": {
  "uid:501": {"ais": {"read": true, "max_age_seconds": 3600}},
  "uid:502": {"ports": {"read": true, "max_age_seconds": 31536000}}
}}

Only ais, registry, ports and sanctions are recognized. Each listed source
requires a boolean read and positive integer expiry in seconds. Unlisted
accounts/sources and invalid policies grant nothing. Age is measured from
snapshot fetched UTC and additionally from each AIS fix; expiry is exclusive.
This filters exports, never deletes originals or revokes existing copies.

Use a trusted local launcher with a fixed policy path, protected directories,
trusted source-to-document mapping and system clock. Use root-owned 0644
policy files for managed installs; account-owned files are for personal use.
Protect raw snapshots and exported files separately with OS permissions.
Anyone controlling the policy, code or raw files can bypass this filter.
Never use a caller-selected policy for privileged exports or use this in a
shared service: all requests would have the server's UID.
"""

from datetime import datetime, timezone
import json
import math
import os
from pathlib import Path
import re
import stat


_ROWS = {"ais": "vessels", "registry": "edges", "ports": "ports", "sanctions": "vessels"}
_LIMIT = 1024 * 1024


def principal() -> str:
    """Return the kernel's real UID. Refuse unsupported or setuid execution."""
    if os.name != "posix" or os.getuid() != os.geteuid():
        raise PermissionError("local POSIX account required")
    return f"uid:{os.getuid()}"


def _unique(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate policy key")
    return obj


def _read_policy(path):
    flags = os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW
    with os.fdopen(os.open(path, flags), "rb") as stream:
        info = os.fstat(stream.fileno())
        if (not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_size > _LIMIT
                or info.st_uid not in (0, os.getuid()) or info.st_mode & 0o022):
            raise PermissionError("unsafe policy file")
        raw = stream.read(_LIMIT + 1)
        if len(raw) != info.st_size or os.fstat(stream.fileno()).st_ctime_ns != info.st_ctime_ns:
            raise ValueError("policy changed during read")
    return json.loads(raw.decode("utf-8"), object_pairs_hook=_unique)


def _load(path):
    policy = _read_policy(path)
    if not isinstance(policy, dict) or policy.keys() != {"operators"}:
        raise ValueError("expected operators")
    operators = policy["operators"]
    if not isinstance(operators, dict):
        raise ValueError("invalid operators")
    for account, grants in operators.items():
        if not re.fullmatch(r"uid:(0|[1-9][0-9]*)", account) or not isinstance(grants, dict):
            raise ValueError("invalid account")
        for source, rule in grants.items():
            _validate(source, rule)
    return operators


def _validate(source, rule):
    if source not in _ROWS or not isinstance(rule, dict) or rule.keys() != {"read", "max_age_seconds"}:
        raise ValueError("invalid source rule")
    seconds = rule["max_age_seconds"]
    if type(rule["read"]) is not bool or type(seconds) is not int or seconds <= 0:
        raise ValueError("invalid permission or expiry")


def _track(row, now, fetched, seconds):
    points = row["points"]
    if not isinstance(points, list):
        raise ValueError("invalid AIS track")
    current = []
    for point in points:
        if not isinstance(point, list) or len(point) != 3:
            raise ValueError("invalid AIS fix")
        stamp = point[0]
        if type(stamp) is not int or not 0 <= stamp <= fetched:
            raise ValueError("invalid AIS time")
        if now - stamp < seconds:
            current.append(point)
    return {**row, "points": current} if current else None


def _matches_source(source, doc):
    if not isinstance(doc, dict):
        return False
    field = _ROWS[source]
    if doc.keys() & set(_ROWS.values()) != {field} or not isinstance(doc[field], list):
        return False
    # AIS and sanctions both use vessels. Never pass tracks through a
    # sanctions grant, which would bypass the AIS retention check.
    return all(isinstance(row, dict) and ("points" in row) == (source == "ais")
               for row in doc[field])


def _current(source, doc, now, seconds):
    if not _matches_source(source, doc):
        return None
    stamp = doc.get("fetched")
    if not isinstance(stamp, str) or not re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", stamp, re.ASCII):
        return None
    fetched = datetime.fromisoformat(stamp[:-1]).replace(tzinfo=timezone.utc).timestamp()
    if not 0 <= now - fetched < seconds:
        return None
    if source != "ais":
        return doc
    vessels = [_track(row, now, fetched, seconds) for row in doc["vessels"]]
    retained = [row for row in vessels if row is not None]
    return {**doc, "vessels": retained} if retained else None


def authorize(policy_path: Path, data: dict, now: float) -> dict:
    """Return only readable, unexpired documents at Unix time now (seconds)."""
    try:
        if type(now) not in (int, float) or not math.isfinite(now) or not isinstance(data, dict):
            return {}
        account = principal()
        grants = _load(policy_path).get(account, {})
    except (OSError, TypeError, ValueError, OverflowError, RecursionError):
        return {}
    allowed = {}
    for source, rule in grants.items():
        if not rule["read"]:
            continue
        try:
            doc = _current(source, data.get(source), now, rule["max_age_seconds"])
        except (KeyError, TypeError, ValueError, OverflowError, OSError):
            continue
        if doc is not None:
            allowed[source] = doc
    return allowed
