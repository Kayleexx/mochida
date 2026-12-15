#!/usr/bin/env python3
"""Drive real process churn while the village runs, on an isolated display.

    xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/churn.py SECONDS

Spawns and kills short-lived children from several distinct binaries, so the
village sees new application families appear, grow, merge and exit. It never
touches a process it did not start.
"""

import os
import random
import shutil
import signal
import subprocess
import sys
import time

FAMILIES = ["nibble", "burrow", "tumble", "glimmer", "puddle", "thistle"]


def binaries(root):
    made = []
    for name in FAMILIES:
        path = os.path.join(root, name)
        if not os.path.exists(path):
            shutil.copy(shutil.which("sleep") or "/bin/sleep", path)
            os.chmod(path, 0o755)
        made.append(path)
    return made


def stop(signum, frame):
    raise SystemExit(0)


def main(argv):
    seconds = float(argv[0]) if argv else 60.0
    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)
    root = os.environ.get("CHURN_DIR", "/tmp/mochida-churn")
    os.makedirs(root, exist_ok=True)
    paths = binaries(root)
    live = []
    deadline = time.time() + seconds
    print(f"churn: {seconds:.0f} s of arrivals and exits", flush=True)
    try:
        run(deadline, paths, live)
    finally:
        for child in live:
            if child.poll() is None:
                child.kill()
                child.wait()
    print("churn: done", flush=True)


def run(deadline, paths, live):
    while time.time() < deadline:
        if not live or (len(live) < 24 and random.random() < 0.8):
            path = random.choice(paths)
            child = subprocess.Popen([path, "900"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            live.append(child)
        else:
            victim = live.pop(random.randrange(len(live)))
            victim.send_signal(signal.SIGKILL)
            victim.wait()
        time.sleep(random.uniform(0.08, 0.45))


if __name__ == "__main__":
    main(sys.argv[1:])
