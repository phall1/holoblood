"""Serve one trusted maritime HTML export and its local snapshots on loopback."""

import argparse
from datetime import datetime
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import threading
import time
from tempfile import TemporaryDirectory


HERE = Path(__file__).resolve().parent
SCRIPTS = {name: HERE / f"{name}.py" for name in ("ais", "ports", "registry", "sanctions")}
OUTPUT_OPTION = {"ais", "ports"}
PAGE_LIMIT = 64 * 1024 * 1024
SNAPSHOT_LIMIT = 16 * 1024 * 1024
FINTRAFFIC = "https://www.digitraffic.fi/en/marine-traffic/"


def read_file(path, limit):
    # Pin one generation across atomic replacements. Reject in-place changes.
    flags = os.O_RDONLY | os.O_NONBLOCK | getattr(os, "O_NOFOLLOW", 0)
    with os.fdopen(os.open(path, flags), "rb") as stream:
        before = os.fstat(stream.fileno())
        if not stat.S_ISREG(before.st_mode) or not 0 < before.st_size <= limit:
            raise ValueError("expected a nonempty regular file within the size limit")
        body = stream.read(before.st_size)
        after = os.fstat(stream.fileno())
        if (len(body) != before.st_size or after.st_size != before.st_size
                or after.st_mtime_ns != before.st_mtime_ns):
            raise ValueError("file changed during read")
        return body


def invalid_constant(value):
    raise ValueError(f"invalid JSON number: {value}")


def unique_object(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate JSON key")
    return obj


def read_snapshot(path):
    raw = read_file(path, SNAPSHOT_LIMIT)
    # Validate, then embed verbatim to preserve the original number precision.
    json.loads(raw.decode("utf-8"), parse_constant=invalid_constant,
               object_pairs_hook=unique_object)
    return raw


def snapshots(data, errors, freshness):
    parts = []
    unavailable = {}
    for name in SCRIPTS:
        try:
            raw = read_snapshot(data / f"{name}.json")
            if name in freshness:
                state = freshness[name].copy()
                state["current"] = state.pop("digest") == hashlib.sha256(raw).digest()
                freshness[name] = state
            parts.append(b'"' + name.encode() + b'":' + raw)
        except (OSError, ValueError, RecursionError):
            unavailable[name] = f"{name}.json unavailable or invalid"
    if unavailable:
        failure = {"error": "Snapshots unavailable", "errors": {**unavailable, **errors}}
        return 503, json.dumps(failure).encode()
    if errors:
        parts.append(b'"errors":' + json.dumps(errors, sort_keys=True).encode())
    if freshness:
        parts.append(b'"freshness":' + json.dumps(freshness, sort_keys=True).encode())
    return 200, b"{" + b",".join(parts) + b"}"


def sample_time(doc):
    acquired = datetime.fromisoformat(doc["fetched"].replace("Z", "+00:00"))
    if acquired.tzinfo is None or acquired.timestamp() > time.time():
        raise ValueError("invalid acquisition time")
    latest = max(row["points"][-1][0] for row in doc["vessels"])
    if not acquired.timestamp() - 3600 <= latest <= acquired.timestamp():
        raise ValueError("expected a fix from the last hour")
    return acquired, latest


def verify_sample(raw, previous):
    doc = json.loads(raw)
    if not isinstance(doc, dict) or doc.get("source") != FINTRAFFIC:
        raise ValueError("expected Fintraffic AIS")
    if doc.get("license") != "https://creativecommons.org/licenses/by/4.0/":
        raise ValueError("missing Fintraffic license")
    try:
        acquired, latest = sample_time(doc)
        if previous.get("source") == FINTRAFFIC:
            before, fix = sample_time(previous)
            if acquired <= before or latest < fix:
                raise ValueError("AIS sample did not advance or last fix regressed")
    except (AttributeError, IndexError, KeyError, TypeError, OverflowError) as exc:
        raise ValueError("invalid Fintraffic sample") from exc


def collect(name, data):
    path = data / f"{name}.json"
    command = [sys.executable, str(SCRIPTS[name])]
    with TemporaryDirectory(dir=data) as tmp:
        output = path
        previous = {}
        if name in OUTPUT_OPTION:
            output = Path(tmp) / path.name
            # AIS uses the previous generation to retain track history.
            if name == "ais" and path.exists():
                history = read_snapshot(path)
                previous = json.loads(history)
                output.write_bytes(history)
            command.extend(["--output", str(output)])
        subprocess.run(command, cwd=HERE.parent,
                       stdin=subprocess.DEVNULL, timeout=300, check=True)
        raw = read_snapshot(output)
        if name == "ais":
            verify_sample(raw, previous)
        if output != path:
            output.replace(path)
        return hashlib.sha256(raw).digest()


def refresh(name, interval, server, stop):
    failures = 0
    success = digest = None
    while not stop.is_set():
        try:
            digest = collect(name, server.data)
        except (OSError, subprocess.SubprocessError, ValueError, RecursionError) as exc:
            print(f"{name} refresh failed: {exc}", file=sys.stderr, flush=True)
            error = f"Refresh failed: {type(exc).__name__}"
            failures += 1
        else:
            success = int(time.time())
            failures = 0
        delay = min(threading.TIMEOUT_MAX, interval * 2 ** min(failures, 4))
        with server.read_lock:
            if failures:
                server.errors[name] = error
            else:
                server.errors.pop(name, None)
            server.freshness[name] = dict(lastSuccess=success, digest=digest,
                                          interval=interval, failures=failures,
                                          nextAttempt=int(time.time() + delay))
        stop.wait(delay)


class Server(ThreadingHTTPServer):
    def __init__(self, page, data, port):
        self.page = read_file(page, PAGE_LIMIT)
        self.data = data
        self.errors = {}
        self.freshness = {}
        self.read_lock = threading.Lock()
        super().__init__(("127.0.0.1", port), Handler)
        self.hosts = {f"127.0.0.1:{self.server_port}", f"localhost:{self.server_port}"}
        if self.server_port == 80:
            self.hosts.update(("127.0.0.1", "localhost"))


class Handler(BaseHTTPRequestHandler):
    timeout = 10

    def reply(self, status, body, mime="text/plain", etag=None):
        self.send_response(status)
        self.send_header("Cache-Control", "no-cache" if etag else "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Cross-Origin-Resource-Policy", "same-origin")
        self.send_header("X-Frame-Options", "DENY")
        if etag:
            self.send_header("ETag", etag)
        if status != 304:
            self.send_header("Content-Type", mime + "; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD" and status != 304:
            self.wfile.write(body)

    def do_GET(self):
        hosts = self.headers.get_all("Host", [])
        if len(hosts) != 1 or hosts[0].lower() not in self.server.hosts:
            return self.reply(403, b"Invalid Host")
        path = self.path.partition("?")[0]
        if path == "/":
            return self.reply(200, self.server.page, "text/html")
        if path != "/snapshots.json":
            return self.reply(404, b"Not found")
        with self.server.read_lock:
            status, body = snapshots(self.server.data, self.server.errors.copy(),
                                     self.server.freshness.copy())
        if status != 200:
            return self.reply(status, body, "application/json")
        tag = '"' + hashlib.sha256(body).hexdigest() + '"'
        validators = self.headers.get("If-None-Match", "").split(",")
        if any(item.strip() in ("*", tag, "W/" + tag) for item in validators):
            status = 304
        self.reply(status, body, "application/json", tag)

    do_HEAD = do_GET


def arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("page", type=Path, metavar="PAGE.html")
    parser.add_argument("--data", type=Path, default=HERE / "data")
    parser.add_argument("--port", type=int, default=8000, help="default 8000; 0 selects a free port")
    parser.add_argument("--refresh", choices=SCRIPTS, action="append", default=[],
                        help="run immediately and periodically (repeatable); AIS and ports support custom --data")
    parser.add_argument("--interval", type=float, default=300,
                        help="seconds after success; failures back off up to 16× (minimum 60, default 300)")
    args = parser.parse_args()
    if not 0 < args.interval <= threading.TIMEOUT_MAX or not 0 <= args.port <= 65535:
        parser.error("expected a positive finite interval and port 0–65535")
    if args.page.suffix.lower() != ".html":
        parser.error("page must be an .html export")
    if args.refresh and args.interval < 60:
        parser.error("--refresh requires --interval of at least 60 seconds")
    args.data = args.data.resolve()
    fixed = set(args.refresh) - OUTPUT_OPTION
    if fixed and args.data != (HERE / "data").resolve():
        parser.error(f"refreshing {', '.join(sorted(fixed))} requires --data maritime/data")
    return args, parser


def main():
    args, parser = arguments()
    try:
        server = Server(args.page, args.data, args.port)
    except (OSError, ValueError) as exc:
        parser.error(str(exc))
    with server:
        stop = threading.Event()
        for name in dict.fromkeys(args.refresh):
            threading.Thread(target=refresh, daemon=True,
                             args=(name, args.interval, server, stop)).start()
        print(f"http://127.0.0.1:{server.server_port}/", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
        finally:
            stop.set()


if __name__ == "__main__":
    main()
