"""Local, append-only export receipts for a private POSIX directory.

Use a dedicated directory under trusted parents, outside served data. Call init
explicitly during setup. Record only safe metadata: events are plaintext.
verify returns ok, count and head (the latest receipt); corruption raises
ValueError, filesystem and permission errors raise OSError.

The authenticated head detects tail removal while the head remains current.
Anyone with the key (including the service account) can forge history. Rolling
back the log and head together, or replacing the entire directory, requires
an independently retained receipt/checkpoint to detect. Locks are advisory.
A crash between log fsync and head replacement can leave an uncommitted tail;
verification and further writes then fail closed pending operator review.
"""

from contextlib import contextmanager
import fcntl
import hmac
import json
import os
from pathlib import Path
import secrets
import stat


@contextmanager
def _locked(directory):
    fd = os.open(directory, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        info = os.fstat(fd)
        if info.st_uid != os.geteuid() or stat.S_IMODE(info.st_mode) != 0o700:
            raise PermissionError("audit directory must be owner-only (0700)")
        fcntl.flock(fd, fcntl.LOCK_EX)
        yield fd
    finally:
        os.close(fd)


@contextmanager
def _file(fd, name, mode="rb"):
    flags = {"rb": os.O_RDONLY, "xb": os.O_WRONLY | os.O_CREAT | os.O_EXCL,
             "ab": os.O_WRONLY | os.O_APPEND}
    raw = os.open(name, flags[mode] | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600, dir_fd=fd)
    with os.fdopen(raw, mode) as stream:
        info = os.fstat(raw)
        if (not stat.S_ISREG(info.st_mode) or info.st_nlink != 1
                or info.st_uid != os.geteuid() or stat.S_IMODE(info.st_mode) != 0o600):
            raise PermissionError(f"expected private regular audit file (0600): {name}")
        yield stream
        if mode != "rb":
            stream.flush()
            os.fsync(raw)


def _mac(key, data):
    return hmac.digest(key, data, "sha256").hex()


def _head(key, count, receipt):
    body = f"head-v1:{count}:{receipt}".encode()
    return body + b":" + _mac(key, body).encode() + b"\n"


def _record(key, count, previous, event):
    if not isinstance(event, dict):
        raise ValueError("audit event must be a JSON object")
    body = json.dumps({"seq": count, "previous": previous, "event": event},
                      sort_keys=True, separators=(",", ":"), allow_nan=False).encode()
    receipt = _mac(key, b"record-v1:" + body)
    return receipt, body[:-1] + b',"receipt":"' + receipt.encode() + b'"}\n'


def _check(fd):
    with _file(fd, "key") as stream:
        key = stream.read(33)
    if len(key) != 32:
        raise ValueError("invalid audit key")
    count = 0
    receipt = "0" * 64
    with _file(fd, "events.jsonl") as stream:
        for count, line in enumerate(stream, 1):
            try:
                row = json.loads(line)
                event = row.get("event") if isinstance(row, dict) else None
                receipt, expected = _record(key, count, receipt, event)
            except (ValueError, RecursionError) as exc:
                raise ValueError(f"invalid audit record {count}") from exc
            if not hmac.compare_digest(line, expected):
                raise ValueError(f"invalid audit record {count}")
    expected = _head(key, count, receipt)
    with _file(fd, "head") as stream:
        if not hmac.compare_digest(stream.read(len(expected) + 1), expected):
            raise ValueError("audit head mismatch")
    return key, count, receipt


def init(directory: Path):
    """Initialize an empty directory or verify an existing trail without repair."""
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    with _locked(directory) as fd:
        if os.listdir(fd):
            _check(fd)
            return
        key = secrets.token_bytes(32)
        with _file(fd, "key", "xb") as stream:
            stream.write(key)
        with _file(fd, "events.jsonl", "xb"):
            pass
        with _file(fd, "head", "xb") as stream:
            stream.write(_head(key, 0, "0" * 64))
        os.fsync(fd)


def append(directory: Path, event: dict) -> str:
    """Verify history and durably append one event, returning its hex receipt."""
    with _locked(directory) as fd:
        key, count, previous = _check(fd)
        receipt, line = _record(key, count + 1, previous, event)
        # JSON may coerce non-string mapping keys, changing canonical order.
        if json.loads(line)["event"] != event:
            raise ValueError("audit event must round-trip through JSON")
        pending = "head." + secrets.token_hex(16)
        with _file(fd, pending, "xb") as stream:
            stream.write(_head(key, count + 1, receipt))
        with _file(fd, "events.jsonl", "ab") as stream:
            stream.write(line)
        os.replace(pending, "head", src_dir_fd=fd, dst_dir_fd=fd)
        os.fsync(fd)
        return receipt


def verify(directory: Path) -> dict:
    """Authenticate every record and the independent head, or raise."""
    with _locked(directory) as fd:
        _, count, receipt = _check(fd)
        return {"ok": True, "count": count, "head": receipt}
