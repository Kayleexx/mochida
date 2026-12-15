"""Prove that a partial present leaves no stale pixels behind.

  xvfb-run -a -s '-screen 0 1440x900x24' python3 scripts/frames.py

The application can compare the buffer it is about to present with a full
expansion of the same canvas (`MOCHIDA_VERIFY_PRESENT=1`) and reports any pixel
that differs, which is exactly the stale-pixel and rectangular-artefact class of
defect. This drives the states that change the background under the damage
model — night toggles, zoom, scrolling, window sizes that do not divide by the
scale — and fails if any mismatch is reported.
"""
import os
import subprocess as sp
import sys
import tempfile
import time

binary = os.environ.get("BIN", "target/release/mochida")
KEYS = ["n", "n", "plus", "plus", "minus", "0", "n", "n", "1", "Right", "Right", "Left"]
SIZES = [(903, 575), (617, 401), (1280, 720), (1001, 700), (447, 289)]


def x(*args):
    return sp.run(["xdotool", *map(str, args)], capture_output=True, check=False)


with tempfile.TemporaryDirectory() as home:
    env = dict(os.environ, XDG_CONFIG_HOME=home + "/cfg", XDG_DATA_HOME=home,
               MOCHIDA_VERIFY_PRESENT="1")
    env.pop("WAYLAND_DISPLAY", None)
    kids = [sp.Popen(["sleep", "300"]) for _ in range(120)]
    app = sp.Popen([binary], env=env, stderr=sp.PIPE, text=True)
    try:
        win = sp.check_output(["xdotool", "search", "--sync", "--name", "^mochida$"],
                              timeout=8).decode().splitlines()[0]
        x("windowfocus", win)
        time.sleep(4)
        for key in KEYS:
            x("key", "--window", win, key)
            time.sleep(0.7)
        for w, h in SIZES:
            x("windowsize", win, w, h)
            time.sleep(1.2)
            for key in ["n", "n", "Right", "Left"]:
                x("key", "--window", win, key)
                time.sleep(0.8)
    finally:
        alive = app.poll() is None
        app.terminate()
        errors = app.communicate(timeout=10)[1] or ""
        for kid in kids:
            kid.terminate()
            kid.wait()

mismatch = [line for line in errors.splitlines() if line.startswith("present mismatch")]
verified = [line for line in errors.splitlines() if line.startswith("verified ")]
panicked = "panicked" in errors
print(f"{len(mismatch)} stale-pixel reports, {len(verified)} verification checkpoints")
for line in mismatch[:5]:
    print(" ", line)
problems = []
if not alive:
    problems.append("the application exited during the run")
if panicked:
    problems.append("the application panicked")
if mismatch:
    problems.append("the presented buffer did not match the canvas")
if not verified:
    problems.append("no partial present was compared, so nothing was verified")
for problem in problems:
    print("FAIL:", problem)
sys.exit(1 if problems else 0)
