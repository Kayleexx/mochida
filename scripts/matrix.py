"""Run the qualification matrix: every scenario the release asks for.

  xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/matrix.py OUTDIR

Each scenario starts the application in private XDG directories against
harness-owned sleep children, samples CPU, RSS and PSS from /proc, and reads
the presented frame rate and input latency back from the application's own
MOCHIDA_TIMING report. Nothing here touches a real process.
"""
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile
import time

out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
binary = os.environ.get("BIN", "target/release/mochida")
seconds = int(os.environ.get("SECONDS", "20"))
hz = os.sysconf("SC_CLK_TCK")


def children(n):
    return [sp.Popen(["sleep", str(seconds * 4 + 120)]) for _ in range(n)]


class Died(Exception):
    """The application left the machine mid-scenario."""


def snapshot(root):
    try:
        data = (root / "stat").read_text().rsplit(")", 1)[1].split()
    except OSError as e:
        raise Died(str(e)) from e
    ticks = int(data[11]) + int(data[12])
    roll = (root / "smaps_rollup").read_text()
    rss = int(roll.split("Rss:")[1].split()[0])
    pss = int(roll.split("Pss:")[1].split()[1 - 1].split()[0]) if "Pss:" in roll else rss
    return time.monotonic(), ticks, rss, pss


def drive(win, script):
    for step in script:
        kind, arg = step
        if kind == "key":
            sp.run(["xdotool", "key", "--window", win, arg], check=True)
        elif kind == "move":
            sp.run(["xdotool", "mousemove", "--window", win, *map(str, arg)], check=True)
        elif kind == "click":
            sp.run(["xdotool", "click", "--window", win, "1"], check=True)
        time.sleep(0.12)


def scenario(name, args=(), flags=(), script=(), procs=200, repeat=False):
    record = {"scenario": name}
    kids = children(procs)
    try:
        with tempfile.TemporaryDirectory() as home:
            env = dict(os.environ, XDG_CONFIG_HOME=home + "/cfg", XDG_DATA_HOME=home + "/data",
                       XDG_CACHE_HOME=home + "/cache", MOCHIDA_TIMING="1")
            env.pop("WAYLAND_DISPLAY", None)
            if flags:
                cfg = Path(home) / "cfg/mochida"
                cfg.mkdir(parents=True)
                (cfg / "config.toml").write_text("\n".join(flags) + "\n")
            app = sp.Popen([binary, *args], env=env, stdout=sp.DEVNULL,
                           stderr=sp.PIPE, text=True)
            root = Path("/proc") / str(app.pid)
            try:
                if "--headless" in args:
                    time.sleep(3)
                    t0, a, *_ = snapshot(root)
                    rss = []
                    pss = []
                    for _ in range(seconds):
                        time.sleep(1)
                        _, _, r, p = snapshot(root)
                        rss.append(r)
                        pss.append(p)
                    t1, ticks, *_ = snapshot(root)
                else:
                    win = sp.check_output(["xdotool", "search", "--sync", "--name",
                                           "^mochida$"], timeout=8).decode().splitlines()[0]
                    sp.run(["xdotool", "windowfocus", win])
                    time.sleep(4)
                    if script and not repeat:
                        drive(win, script)
                        time.sleep(1)
                    t0, a, *_ = snapshot(root)
                    rss = []
                    pss = []
                    for _ in range(seconds):
                        if script and repeat:
                            drive(win, script)
                        time.sleep(1)
                        _, _, r, p = snapshot(root)
                        rss.append(r)
                        pss.append(p)
                    t1, ticks, *_ = snapshot(root)
            except Died:
                app.terminate()
                tail = (app.communicate(timeout=10)[1] or "").strip().splitlines()
                record["crashed"] = tail[-3:] if tail else ["no error output"]
                print(json.dumps(record), flush=True)
                return record
            finally:
                if app.poll() is None:
                    app.terminate()
                errors = app.communicate(timeout=10)[1] or ""
            elapsed = t1 - t0
            rss.sort()
            pss.sort()
            record.update({
                "cpu": round(100 * (ticks - a) / hz / elapsed, 2),
                "rss": rss[len(rss) // 2],
                "pss": pss[len(pss) // 2],
                "rss_max": rss[-1],
            })
            frames = [l for l in errors.splitlines() if l.startswith("32 frames")]
            if frames:
                m = re.search(r"p50 (\d+) us p95 (\d+) us.*?([\d.]+) fps", frames[-1])
                if m:
                    record.update({"frame_p50": int(m.group(1)), "frame_p95": int(m.group(2)),
                                   "fps": float(m.group(3))})
            latency = [l for l in errors.splitlines() if l.startswith("input to present")]
            if latency:
                record["latency_us"] = [int(l.split()[3]) for l in latency]
            record["gaps"] = errors.count("observation gap")
            record["dropped"] = sum(1 for l in errors.splitlines() if "dropped" in l and "queue" in l)
    finally:
        for k in kids:
            k.terminate()
            k.wait()
    print(json.dumps(record), flush=True)
    return record


def main():
    rows = []
    rows.append(scenario("idle village", procs=150))
    rows.append(scenario("autonomous movement", procs=300))
    rows.append(scenario("continuous interaction", procs=300, repeat=True,
                         script=[("key", "Right"), ("key", "Left"), ("key", "Down"),
                                 ("key", "Up")]))
    rows.append(scenario("petting and treats", procs=300, repeat=True,
                         script=[("click", None)]))
    rows.append(scenario("bell gathering", procs=300,
                         script=[("key", "o"), ("key", "Down"), ("key", "Down"),
                                 ("key", "Down"), ("key", "Return")]))
    rows.append(scenario("night", procs=300, script=[("key", "n")]))
    rows.append(scenario("churn", procs=200, repeat=True, script=[("key", "t")]))
    rows.append(scenario("pocket", procs=300, args=("--companion",)))
    rows.append(scenario("reduced motion", procs=300, flags=["reduced_motion=true"]))
    rows.append(scenario("low power", procs=300, args=("--low-power",)))
    rows.append(scenario("rest", procs=300, script=[("key", "h")]))
    rows.append(scenario("headless", procs=300, args=("--headless",)))
    for pace in ("eco", "balanced", "smooth"):
        rows.append(scenario(f"pace {pace}", procs=300, flags=[f'pace="{pace}"']))
    (out / "matrix.json").write_text(json.dumps(rows, indent=2))
    keys = ["cpu", "rss", "pss", "fps", "frame_p50", "frame_p95", "latency_us"]
    print("\n| scenario | " + " | ".join(keys) + " |")
    print("| --- |" + " ---: |" * len(keys))
    for r in rows:
        print("| " + r["scenario"] + " | " + " | ".join(
            str(r.get(k, "-")) for k in keys) + " |")


main()
