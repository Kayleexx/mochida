#!/usr/bin/env python3
"""Attribute resident memory growth to heap, mappings and SQLite during churn.

Every interval it records VmRSS, anonymous and file-backed resident memory, the
largest single mapping, and the five biggest mappings by name, while a churn
loop keeps replacing short-lived children. Growth that lands in `[heap]` or
anonymous memory is a leak or allocator retention in the app; growth in a file
mapping is a mapping of the archive or the display.
"""
import argparse
import re
import os
import subprocess as sp
import tempfile
import time
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--minutes", type=float, default=10.0)
parser.add_argument("--interval", type=float, default=10.0)
parser.add_argument("--children", type=int, default=200)
parser.add_argument("--churn-every", type=float, default=20.0)
parser.add_argument("--bin", default="target/release/mochida")
parser.add_argument("--out", default="bloat")
parser.add_argument("--seed-archive", default=None)
args = parser.parse_args()

out = Path(args.out).resolve()
out.mkdir(parents=True, exist_ok=True)


def status(pid):
    fields = {}
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        key, _, value = line.partition(":")
        fields[key] = value.strip()
    return fields


def rollup(pid):
    fields = {}
    for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():
        key, _, value = line.partition(":")
        if value.strip().endswith("kB"):
            fields[key] = int(value.split()[0])
    return fields


HEADER = re.compile(r"^[0-9a-f]+-[0-9a-f]+ ")


def mappings(pid):
    """Largest resident mappings, by name, from the per-mapping smaps.

    A mapping header is an address range, and the low digits of a real range are
    ordinary hex, so the range is matched as a whole rather than by first digit.
    """
    rows = []
    name = "[anon]"
    for line in Path(f"/proc/{pid}/smaps").read_text().splitlines():
        if HEADER.match(line):
            parts = line.split()
            if len(parts) >= 6:
                name = parts[5]
            elif len(parts) >= 2 and parts[1] == "rw-p":
                name = "[anon]"
            else:
                name = "[ro]"
        elif line.startswith("Rss:"):
            rows.append((int(line.split()[1]), name))
    rows.sort(reverse=True)
    return rows


def archive(data):
    db = data / "mochida/history.sqlite3"
    return db.stat().st_size if db.exists() else 0


def main():
    work = Path(tempfile.mkdtemp(prefix="mochida-bloat-", dir=out))
    data = work / "data"
    data.mkdir()
    if args.seed_archive:
        (data / "mochida").mkdir()
        (data / "mochida/history.sqlite3").write_bytes(Path(args.seed_archive).read_bytes())
    env = dict(os.environ, XDG_CONFIG_HOME=str(work / "conf"), XDG_DATA_HOME=str(data))
    env.pop("WAYLAND_DISPLAY", None)
    env.setdefault("MOCHIDA_TIMING", "1")
    children = [sp.Popen(["sleep", str(int(args.minutes * 120))]) for _ in range(args.children)]
    process = sp.Popen([args.bin], env=env, stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    lines = []
    started = time.monotonic()
    next_churn = started + args.churn_every
    next_sample = started + 20
    try:
        while time.monotonic() - started < args.minutes * 60:
            if process.poll() is not None:
                lines.append("app exited early")
                break
            now = time.monotonic()
            if now >= next_churn:
                keep = children[: args.children // 2]
                for child in children[len(keep) :]:
                    child.terminate()
                    child.wait()
                children = keep + [
                    sp.Popen(["sleep", str(int(args.minutes * 120))])
                    for _ in range(args.children - len(keep))
                ]
                next_churn += args.churn_every
            if now >= next_sample:
                st = status(process.pid)
                ro = rollup(process.pid)
                top = mappings(process.pid)[:5]
                anon = ro.get("Anonymous", 0)
                heap = sum(r for r, n in top if n == "[heap]")
                lines.append(
                    f"{now - started:7.0f}s rss={ro.get('Rss', 0):6d} anon_rss={anon:6d} "
                    f"file_rss={ro.get('Rss', 0) - anon:6d} anon_pss={ro.get('Pss_Anon', 0):6d} "
                    f"file_pss={ro.get('Pss_File', 0):6d} heap_rss={heap:6d} "
                    f"db={archive(data):8d} vd={st.get('VmData', '?')} "
                    + " ".join(f"{n}:{r}" for r, n in top)
                )
                next_sample += args.interval
            time.sleep(0.5)
    finally:
        process.terminate()
        try:
            process.wait(timeout=15)
        except sp.TimeoutExpired:
            process.kill()
            process.wait()
        for child in children:
            child.terminate()
            child.wait()
    text = "\n".join(lines)
    (out / "bloat.log").write_text(text + "\n")
    print(text)


if __name__ == "__main__":
    main()
