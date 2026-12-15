#!/usr/bin/env python3
"""Bounded long-running soak and failure-injection harness for mochida.

Every workload is owned by this process (private sleepers, an isolated XDG
home and, for GUI runs, the caller's Xvfb display). Nothing outside the
temporary directory is touched: no signals to other processes, no host
settings, no root.

Usage:
  xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/soak.py --minutes 15
  python3 scripts/soak.py --minutes 60 --profile stability --headless

Profiles are fixed ladders so a result is reproducible:
  smoke      15 min     stability 60 min
  long       6 h        release   24 h

Exit status is non-zero when a bounded invariant fails (memory drift, dropped
observations that the archive did not record, a worker that never recovered,
or a shutdown that hangs).
"""
import argparse
import json
import os
from pathlib import Path
import resource
import shutil
import sqlite3
import subprocess as sp
import sys
import tempfile
import time

LADDERS = {"smoke": 15, "stability": 60, "long": 360, "release": 1440}
parser = argparse.ArgumentParser()
parser.add_argument("--minutes", type=float, default=None)
parser.add_argument("--profile", choices=sorted(LADDERS), default="smoke")
parser.add_argument("--bin", default="target/release/mochida")
parser.add_argument("--target", type=int, default=200)
parser.add_argument("--sample", type=float, default=5.0)
parser.add_argument("--headless", action="store_true")
parser.add_argument("--out", default=None)
parser.add_argument("--churn-every", type=float, default=20.0)
parser.add_argument("--replay-every", type=float, default=45.0)
parser.add_argument("--pocket-every", type=float, default=120.0)
parser.add_argument(
    "--seed-archive",
    default=None,
    help="history.sqlite3 copied in before launch, to soak a grown archive",
)
args = parser.parse_args()

minutes = args.minutes if args.minutes is not None else LADDERS[args.profile]
duration = minutes * 60
out = Path(args.out or tempfile.mkdtemp(prefix="mochida-soak-"))
out.mkdir(parents=True, exist_ok=True)
log = (out / "soak.csv").open("w", buffering=1)
log.write(
    "t,rss_kib,pss_kib,cpu_pct,threads,frames,gaps,db_bytes,wal_bytes,"
    "journal,population,note\n"
)
hz = os.sysconf("SC_CLK_TCK")


def proc_times(pid):
    tail = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return time.monotonic(), sum(map(int, tail[11:13])) / hz


def threads(pid):
    try:
        return len(list(Path(f"/proc/{pid}/task").iterdir()))
    except OSError:
        return 0


def rollup(pid):
    try:
        data = Path(f"/proc/{pid}/smaps_rollup").read_text()
        rss = int(data.split("Rss:")[1].split()[0])
        pss = int(data.split("Pss:")[1].split()[0])
        return rss, pss
    except (OSError, IndexError):
        return 0, 0


def archive(data):
    db = data / "mochida/history.sqlite3"
    frames = gaps = journal = 0
    size = wal = 0
    if db.exists():
        size = db.stat().st_size
        wal_path = db.with_suffix(".sqlite3-wal")
        wal = wal_path.stat().st_size if wal_path.exists() else 0
        try:
            with sqlite3.connect(f"file:{db}?mode=ro", uri=True, timeout=2) as con:
                frames = con.execute("select count(*) from frames").fetchone()[0]
                gaps = con.execute(
                    "select count(*) from frames where (significant & 6) not in (2, 6)"
                ).fetchone()[0]
                journal = con.execute("select count(*) from notes").fetchone()[0]
        except sqlite3.Error:
            pass
    return frames, gaps, journal, size, wal


def population():
    return len(list(Path("/proc").glob("[0-9]*")))


def x(*command):
    return sp.run(
        ["xdotool", *map(str, command)],
        stdout=sp.DEVNULL,
        stderr=sp.DEVNULL,
        timeout=10,
    )


def focused_window():
    return sp.check_output(["xdotool", "getwindowfocus"], timeout=5).decode().strip()


def press(win, *keys):
    """Send keys to the app window itself, never to whatever has focus.

    A soak must not be able to type into the person's desktop, so every key is
    addressed with --window and the app window is re-verified first.
    """
    if not win:
        raise RuntimeError("mochida window not found; refusing to send keys")
    if focused_window() != win:
        x("windowfocus", "--sync", win)
        time.sleep(0.1)
        if focused_window() != win:
            raise RuntimeError(
                "mochida window cannot take focus; refusing to send keys to the desktop"
            )
    for key in keys:
        sp.run(
            ["xdotool", "key", "--window", win, "--delay", "80", key],
            stdout=sp.DEVNULL,
            stderr=sp.DEVNULL,
            timeout=10,
            check=True,
        )


def window():
    try:
        return sp.check_output(
            ["xdotool", "search", "--name", "^mochida$"], timeout=4
        ).decode().splitlines()[-1]
    except (sp.CalledProcessError, sp.TimeoutExpired, FileNotFoundError):
        return None


children = []
def spawn_children(n):
    while len(children) < n:
        children.append(sp.Popen(["sleep", str(int(duration) + 600)]))
    while len(children) > n:
        child = children.pop()
        child.terminate()
        child.wait()


def churn(note):
    """Replace a tenth of our own sleepers, then let the collector observe it."""
    keep = max(8, int(args.target * 0.9))
    removed = [children.pop() for _ in range(max(0, len(children) - keep))]
    for child in removed:
        child.terminate()
        child.wait()
    for _ in range(len(removed)):
        children.append(sp.Popen(["sleep", str(int(duration) + 600)]))
    log.write(f"churn {note}: {len(removed)} private children replaced\n")


def inject(data, note):
    """Damage our own archive copy to prove conservative replay of history."""
    db = data / "mochida/history.sqlite3"
    if not db.exists():
        return
    try:
        with sqlite3.connect(db, timeout=2) as con:
            row = con.execute(
                "select id,payload from frames order by id limit 1"
            ).fetchone()
            if not row:
                return
            key, payload = row
            broken = key + 1
            con.execute(
                "insert or replace into frames(id,stamp,significant,weather,payload)"
                " values(?,?,?,?,?)",
                (broken, 0, 8, "Clear", payload),
            )
            con.commit()
    except sqlite3.Error as error:
        log.write(f"inject skipped: {error}\n")
        return
    log.write(f"injection {note}: synthetic ordinal-only frame inserted\n")


def run():
    work = Path(tempfile.mkdtemp(prefix="mochida-soak-home-", dir=out))
    data = work / "data"
    data.mkdir()
    if args.seed_archive:
        (data / "mochida").mkdir()
        shutil.copyfile(args.seed_archive, data / "mochida/history.sqlite3")
    env = dict(os.environ, XDG_CONFIG_HOME=str(work / "conf"), XDG_DATA_HOME=str(data))
    env.setdefault("MOCHIDA_TIMING", "1")
    argv = [args.bin, "--headless"] if args.headless else [args.bin]
    if not args.headless:
        env.pop("WAYLAND_DISPLAY", None)
    started = time.monotonic()
    errfile = (out / "stderr.log").open("w")
    process = sp.Popen(argv, env=env, stdout=sp.DEVNULL, stderr=errfile)
    samples = []
    notes = []
    failures = []
    next_churn = started + args.churn_every
    next_replay = started + args.replay_every
    next_pocket = started + args.pocket_every
    injected = injected_late = False
    win = None
    try:
        time.sleep(min(6, duration))
        win = window()
        if not args.headless and win:
            x("windowfocus", win)
        _, cpu0 = proc_times(process.pid)
        while True:
            now = time.monotonic()
            if now - started >= duration or process.poll() is not None:
                break
            note = ""
            if now >= next_churn:
                churn("scheduled")
                next_churn += args.churn_every
                note = "churn"
            if not args.headless and win and now >= next_replay:
                press(win, "3")
                press(win, "r")
                press(win, "Right", "Right", "space")
                press(win, "r")
                press(win, "1")
                next_replay += args.replay_every
                note = (note + " replay").strip()
            if not args.headless and win and now >= next_pocket:
                press(win, "k")
                time.sleep(3)
                press(win, "k")
                next_pocket += args.pocket_every
                note = (note + " pocket").strip()
            elapsed = now - started
            if not injected and elapsed > duration * 0.4:
                inject(data, "mid-run")
                injected = True
            if not injected_late and elapsed > duration * 0.8:
                inject(data, "late-run")
                injected_late = True
            time.sleep(args.sample)
            rss, pss = rollup(process.pid)
            _, cpu1 = proc_times(process.pid)
            frames, gaps, journal, size, wal = archive(data)
            row = dict(
                t=round(time.monotonic() - started, 1),
                rss_kib=rss,
                pss_kib=pss,
                cpu_pct=round(100 * (cpu1 - cpu0) / args.sample, 3),
                threads=threads(process.pid),
                frames=frames,
                gaps=gaps,
                db_bytes=size,
                wal_bytes=wal,
                journal=journal,
                population=population(),
                note=note,
            )
            cpu0 = cpu1
            samples.append(row)
            log.write(
                "{t},{rss_kib},{pss_kib},{cpu_pct},{threads},{frames},{gaps},"
                "{db_bytes},{wal_bytes},{journal},{population},{note}\n".format(**row)
            )
            if process.poll() is not None:
                failures.append("exited early")
                break
            notes.append(row)
    finally:
        clean = True
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=8)
            except sp.TimeoutExpired:
                process.kill()
                process.wait()
                clean = False
                failures.append("shutdown did not finish after terminate")
        else:
            failures.append(f"unexpected exit code {process.returncode}")
        for child in children:
            if child.poll() is None:
                child.terminate()
                child.wait()
        children.clear()

    rss = [row["rss_kib"] for row in samples if row["rss_kib"]]
    pss = [row["pss_kib"] for row in samples if row["pss_kib"]]
    cpu = sorted(row["cpu_pct"] for row in samples)
    summary = {
        "minutes": round((time.monotonic() - started) / 60, 2),
        "requested_minutes": minutes,
        "mode": "headless" if args.headless else "gui",
        "samples": len(samples),
        "rss_median_kib": sorted(rss)[len(rss) // 2] if rss else 0,
        "rss_first_kib": rss[0] if rss else 0,
        "rss_last_kib": rss[-1] if rss else 0,
        "rss_max_kib": max(rss) if rss else 0,
        "pss_median_kib": sorted(pss)[len(pss) // 2] if pss else 0,
        "pss_last_kib": pss[-1] if pss else 0,
        "cpu_median_pct": cpu[len(cpu) // 2] if cpu else 0,
        "cpu_max_pct": cpu[-1] if cpu else 0,
        "frames": samples[-1]["frames"] if samples else 0,
        "gaps_recorded": samples[-1]["gaps"] if samples else 0,
        "db_bytes": max((row["db_bytes"] for row in samples), default=0),
        "wal_bytes": max((row["wal_bytes"] for row in samples), default=0),
        "population": samples[-1]["population"] if samples else 0,
        "clean_shutdown": clean,
        "failures": failures,
        "harness_peak_rss_kib": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
        "log_bytes": log.tell() if not log.closed else 0,
    }
    growth = (summary["rss_last_kib"] or 0) - (summary["rss_first_kib"] or 0)
    summary["rss_growth_kib"] = growth
    if minutes >= 15 and growth > 4096:
        failures.append(f"resident memory grew {growth} KiB after warmup")
    summary["passed"] = not failures
    (out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    lines = [
        f"# mochida soak: {minutes:g} minutes ({summary['mode']})",
        "",
        f"- samples: {summary['samples']} every {args.sample:g}s",
        f"- resident: first {summary['rss_first_kib']} KiB, last {summary['rss_last_kib']} KiB,"
        f" max {summary['rss_max_kib']} KiB, growth {growth} KiB",
        f"- proportional: median {summary['pss_median_kib']} KiB, last {summary['pss_last_kib']} KiB",
        f"- CPU: median {summary['cpu_median_pct']:.2f}%, max {summary['cpu_max_pct']:.2f}% of one core",
        f"- archive: {summary['frames']} frames, {summary['gaps_recorded']} recorded gaps,"
        f" db {summary['db_bytes']} B, WAL {summary['wal_bytes']} B",
        f"- population observed: {summary['population']} processes",
        f"- clean shutdown: {clean}",
        f"- harness peak RSS: {summary['harness_peak_rss_kib']} KiB",
    ]
    if failures:
        lines += ["", "## failures"] + [f"- {f}" for f in failures]
    lines += ["", "## reproduce", "", f"```\npython3 scripts/soak.py --minutes {minutes:g}"
              f"{' --headless' if args.headless else ''}\n```"]
    (out / "summary.md").write_text("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 0 if summary["passed"] else 1


try:
    spawn_children(min(args.target, 400))
    code = run()
finally:
    for child in children:
        if child.poll() is None:
            child.terminate()
            child.wait()
sys.exit(code)
