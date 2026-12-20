"""Serve one trusted maritime HTML export and its local snapshots on loopback."""

import argparse
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import threading


HERE = Path(__file__).resolve().parent
SCRIPTS = {name: HERE / f"{name}.py" for name in ("ais", "ports", "registry", "sanctions")}
OUTPUT_OPTION = {"ais", "ports"}
PAGE_LIMIT = 64 * 1024 * 1024
SNAPSHOT_LIMIT = 16 * 1024 * 1024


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


def snapshots(data, errors):
    parts = []
    unavailable = {}
    for name in SCRIPTS:
        try:
            raw = read_file(data / f"{name}.json", SNAPSHOT_LIMIT)
            # Validate, then embed verbatim to preserve the original number precision.
            json.loads(raw.decode("utf-8"), parse_constant=invalid_constant,
                       object_pairs_hook=unique_object)
            parts.append(b'"' + name.encode() + b'":' + raw)
        except (OSError, ValueError, RecursionError):
            unavailable[name] = f"{name}.json unavailable or invalid"
    if unavailable:
        failure = {"error": "Snapshots unavailable", "errors": {**unavailable, **errors}}
        return 503, json.dumps(failure).encode()
    if errors:
        parts.append(b'"errors":' + json.dumps(errors, sort_keys=True).encode())
    return 200, b"{" + b",".join(parts) + b"}"


def refresh(names, interval, errors, stop, data):
    while not stop.is_set():
        for name in names:
            if stop.is_set():
                return
            command = [sys.executable, str(SCRIPTS[name])]
            if name in OUTPUT_OPTION:
                command.extend(["--output", str(data / f"{name}.json")])
            try:
                subprocess.run(command, cwd=HERE.parent,
                               stdin=subprocess.DEVNULL, timeout=300, check=True)
            except (OSError, subprocess.SubprocessError) as exc:
                print(f"{name} refresh failed: {exc}", file=sys.stderr, flush=True)
                errors[name] = f"Refresh failed: {type(exc).__name__}"
            else:
                errors.pop(name, None)
        stop.wait(interval)


class Server(ThreadingHTTPServer):
    def __init__(self, page, data, port):
        self.page = read_file(page, PAGE_LIMIT)
        self.data = data
        self.errors = {}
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
            status, body = snapshots(self.server.data, self.server.errors.copy())
            if status != 200:
                return self.reply(status, body, "application/json")
            tag = '"' + hashlib.sha256(body).hexdigest() + '"'
            validators = self.headers.get("If-None-Match", "").split(",")
            if any(item.strip() in ("*", tag, "W/" + tag) for item in validators):
                status = 304
            self.reply(status, body, "application/json", tag)

    do_HEAD = do_GET


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("page", type=Path, metavar="PAGE.html")
    parser.add_argument("--data", type=Path, default=HERE / "data")
    parser.add_argument("--port", type=int, default=8000, help="default 8000; 0 selects a free port")
    parser.add_argument("--refresh", choices=SCRIPTS, action="append", default=[],
                        help="run immediately and periodically (repeatable); AIS and ports support custom --data")
    parser.add_argument("--interval", type=float, default=300,
                        help="seconds between refresh rounds (minimum 60, default 300)")
    args = parser.parse_args()
    if not 0 < args.interval <= threading.TIMEOUT_MAX or not 0 <= args.port <= 65535:
        parser.error("expected a positive finite interval and port 0–65535")
    if args.page.suffix.lower() != ".html":
        parser.error("page must be an .html export")
    if args.refresh and args.interval < 60:
        parser.error("--refresh requires --interval of at least 60 seconds")
    data = args.data.resolve()
    fixed = set(args.refresh) - OUTPUT_OPTION
    if fixed and data != (HERE / "data").resolve():
        parser.error(f"refreshing {', '.join(sorted(fixed))} requires --data maritime/data")
    try:
        server = Server(args.page, data, args.port)
    except (OSError, ValueError) as exc:
        parser.error(str(exc))
    with server:
        stop = threading.Event()
        if args.refresh:
            threading.Thread(target=refresh, daemon=True,
                             args=(dict.fromkeys(args.refresh), args.interval, server.errors, stop, data)).start()
        print(f"http://127.0.0.1:{server.server_port}/", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
        finally:
            stop.set()


if __name__ == "__main__":
    main()
