#!/usr/bin/env python3
"""Checks that two holo builds share session files: each reads what the other wrote, both can
write one session at once, a crash's leftovers are harmless, and each waits for the other's lock.

usage: parity/sessions.py REFERENCE CANDIDATE
"""
import fcntl, json, pathlib, subprocess, sys, tempfile, threading, time

HERE = pathlib.Path(__file__).resolve().parent.parent
A, B = (str(pathlib.Path(p).resolve()) for p in sys.argv[1:3])
NAMES = {A: "reference", B: "candidate"}
checks = failed = 0


def check(what, ok, detail=""):
    global checks, failed
    checks += 1
    if not ok:
        failed += 1
        print("FAILED", what, detail)


def holo(binary, root, *args, stdin=""):
    p = subprocess.run([binary, "--root", str(root), *args], input=stdin.encode(), capture_output=True, cwd=HERE)
    return p.returncode, p.stdout, p.stderr


def file_of(root, name="default"): return (pathlib.Path(root) / f"{name}.session.json").read_bytes()


def round_trip(first, second):
    way = f"{NAMES[first]} to {NAMES[second]}"
    with tempfile.TemporaryDirectory() as root:
        holo(first, root, "demo")
        for file in ("graph", "field", "charts", "ncsx"): holo(first, root, "script", f"demo/{file}.js")
        holo(first, root, "snapshot", "kept")
        holo(first, root, "-s", "dots", "demo", "--nodes", "20000")
        for name in ("default", "dots"):
            a, b = holo(first, root, "-s", name, "export"), holo(second, root, "-s", name, "export")
            check(f"{way}: {name} exports the same", a == b and a[0] == 0, b[2][:200])
        check(f"{way}: saved world", holo(first, root, "diff", "kept") == holo(second, root, "diff", "kept"))
        # The other build edits, and the first reads and undoes that.
        before = holo(first, root, "export")
        check(f"{way}: edit", holo(second, root, "timeline", "--time", "4")[0] == 0)
        check(f"{way}: edit read back", json.loads(holo(first, root, "open")[1])["time"] == 4)
        check(f"{way}: undo", holo(first, root, "restore")[0] == 0)
        world = lambda out: {k: v for k, v in json.loads(out[1])["world"].items() if k != "revision"}
        check(f"{way}: undone world", world(holo(second, root, "export")) == world(before))
        for name in ("default", "dots"):
            holo(second, root, "-s", name, "timeline", "--time", "7")
            one = file_of(root, name)
            holo(second, root, "-s", name, "restore"); holo(first, root, "-s", name, "timeline", "--time", "7")
            strip = lambda raw: {k: v for k, v in json.loads(raw)["current"].items() if k != "revision"}
            check(f"{way}: {name} rewritten alike", strip(one) == strip(file_of(root, name)))


def together():
    """Two processes of each build add entities at once; a refused write is retried, none is lost."""
    with tempfile.TemporaryDirectory() as root:
        holo(A, root, "open")
        done, refused, odd = [], [0], []

        def writer(binary, who):
            for i in range(12):
                while True:
                    code, _, err = holo(binary, root, "script", stdin=f"world.put('{who}-{i}',{{kind:'node'}})")
                    if code == 0: done.append(f"{who}-{i}"); break
                    if b"revision conflict" not in err: odd.append(err); return
                    refused[0] += 1
        threads = [threading.Thread(target=writer, args=(b, f"{NAMES[b]}{n}")) for b in (A, B) for n in range(2)]
        for t in threads: t.start()
        for t in threads: t.join()
        check("together: only conflicts are refused", not odd, odd[:1])
        for b in (A, B):
            w = json.loads(holo(b, root, "export")[1])["world"]
            check(f"together: every accepted write is kept ({NAMES[b]})", sorted(w["entities"]) == sorted(done) and len(done) == 48, len(w["entities"]))
            check(f"together: one revision per write ({NAMES[b]})", w["revision"] == len(done), w["revision"])
        print(f"together: {len(done)} writes accepted, {refused[0]} conflicts retried")


def leftovers(binary):
    with tempfile.TemporaryDirectory() as root:
        holo(A, root, "open")
        good = file_of(root)
        for junk in (b"", b'{"current":', good[:40], b"\xff\xfe" * 5000):
            (pathlib.Path(root) / ".holorune.pending").write_bytes(junk)
            check(f"leftover: reads ({NAMES[binary]})", holo(binary, root, "open")[0] == 0 and file_of(root) == good)
            check(f"leftover: listed sessions ({NAMES[binary]})", json.loads(holo(binary, root, "list")[1]) == ["default"])
            check(f"leftover: writes ({NAMES[binary]})", holo(binary, root, "timeline", "--time", "3")[0] == 0)
            check(f"leftover: gone ({NAMES[binary]})", not (pathlib.Path(root) / ".holorune.pending").exists())
            holo(A, root, "restore"); good = file_of(root)


def locked(binary):
    with tempfile.TemporaryDirectory() as root:
        holo(A, root, "open")
        with open(pathlib.Path(root) / ".holorune.lock", "r+") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            p = subprocess.Popen([binary, "--root", root, "timeline", "--time", "9"], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            time.sleep(0.6)
            check(f"lock: a write waits ({NAMES[binary]})", p.poll() is None and json.loads(file_of(root))["current"]["time"] == 0)
            fcntl.flock(lock, fcntl.LOCK_UN)
        p.communicate(timeout=20)
        check(f"lock: then goes through ({NAMES[binary]})", p.returncode == 0 and json.loads(file_of(root))["current"]["time"] == 9)


def killed(binary):
    """Kills writers at random moments: the session must always be whole and writable after."""
    with tempfile.TemporaryDirectory() as root:
        holo(A, root, "demo")
        for i in range(25):
            p = subprocess.Popen([binary, "--root", root, "timeline", "--time", str(i + 10)], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            time.sleep(0.0015 * i); p.kill(); p.communicate()
            for b in (A, B): check(f"killed: readable ({NAMES[binary]} killed, {NAMES[b]} reads)", holo(b, root, "open")[0] == 0)
        check(f"killed: writable ({NAMES[binary]})", holo(A, root, "timeline", "--time", "1")[0] == 0 and holo(B, root, "timeline", "--time", "2")[0] == 0)


round_trip(A, B); round_trip(B, A)
together()
for each in (A, B): leftovers(each); locked(each); killed(each)
print(json.dumps({"checks": checks, "failed": failed}))
sys.exit(failed > 0)
