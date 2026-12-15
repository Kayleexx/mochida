"""Measure input to visible X11 updates. Run only inside an isolated xvfb-run."""

import argparse
import os
import statistics
import subprocess as sp
import tempfile
import time
from pathlib import Path
from select import select

from Xlib import X, display
from Xlib.ext import damage, xtest


def key(dpy, char):
    code = dpy.keysym_to_keycode(ord(char))
    xtest.fake_input(dpy, X.KeyPress, code)
    xtest.fake_input(dpy, X.KeyRelease, code)
    dpy.flush()


def changed(dpy, watch, timeout):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        remaining = max(0, end - time.monotonic())
        if not dpy.pending_events() and not select([dpy], [], [], remaining)[0]:
            return False
        if getattr(dpy.next_event(), "damage", None) == watch:
            return True
    return False


def check_pocket(dpy, win):
    def wait_size(width, height):
        end = time.monotonic() + 2
        while time.monotonic() < end:
            size = win.get_geometry()
            if (size.width, size.height) == (width, height):
                return
            time.sleep(0.01)
        raise RuntimeError(f"expected {width}×{height}, got {size.width}×{size.height}")

    win.configure(width=903, height=575)
    wait_size(903, 575)
    key(dpy, "c")
    wait_size(288, 148)
    win.warp_pointer(100, 50)
    xtest.fake_input(dpy, X.ButtonPress, 1)
    xtest.fake_input(dpy, X.ButtonRelease, 1)
    wait_size(903, 575)


def ambient(pid):
    def cpu_seconds():
        stat = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
        return (int(stat[11]) + int(stat[12])) / os.sysconf("SC_CLK_TCK")

    time.sleep(1)
    cpu = cpu_seconds()
    start = time.monotonic()
    time.sleep(26)
    used = cpu_seconds() - cpu
    elapsed = time.monotonic() - start
    print(
        f"ambient n={len(list(Path('/proc').glob('[0-9]*')))} "
        f"{elapsed:.1f}s CPU={100 * used / elapsed:.2f}% of one core"
    )


def measure(pid, args):
    wid = sp.check_output(
        [
            "xdotool",
            "search",
            "--sync",
            "--onlyvisible",
            "--all",
            "--pid",
            str(pid),
            "--name",
            "^mochida$",
        ],
        timeout=6,
    ).splitlines()[0]
    dpy = display.Display()
    dpy.damage_query_version()
    win = dpy.create_resource_object("window", int(wid))
    win.set_input_focus(X.RevertToParent, X.CurrentTime)
    dpy.sync()
    if args.ambient:
        ambient(pid)
    else:
        panels(dpy, win, args.count, args.check)
    key(dpy, "q")
    dpy.sync()
    dpy.close()


def panels(dpy, win, count, check):
    key(dpy, "6")
    time.sleep(1)
    watch = win.damage_create(damage.DamageReportRawRectangles)
    dpy.sync()
    while dpy.pending_events():
        dpy.next_event()
    times = []
    for i in range(count):
        time.sleep(0.05)
        if dpy.pending_events() and changed(dpy, watch, 0.01):
            raise RuntimeError("unexpected frame between inputs")
        start = time.monotonic()
        key(dpy, "76"[i % 2])
        if not changed(dpy, watch, 1):
            raise RuntimeError("no redraw after input")
        times.append((time.monotonic() - start) * 1000)
    if changed(dpy, watch, 0.5):
        raise RuntimeError("unexpected idle redraw")
    key(dpy, "h")
    if not changed(dpy, watch, 1) or changed(dpy, watch, 0.6):
        raise RuntimeError("expected one rest frame")
    key(dpy, "h")
    if not changed(dpy, watch, 1):
        raise RuntimeError("failed to wake")
    p95 = statistics.quantiles(times, n=20, method="inclusive")[-1]
    print(
        f"key → XDamage n={count} p50={statistics.median(times):.2f} ms "
        f"p95={p95:.2f} ms"
    )
    if check:
        if p95 > 100:
            raise RuntimeError("input delayed by more than 100 ms at p95")
        check_pocket(dpy, win)


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--bin", default="target/release/mochida")
parser.add_argument("--count", type=int, default=40)
mode = parser.add_mutually_exclusive_group()
mode.add_argument(
    "--check", action="store_true", help="check latency and pocket restore"
)
mode.add_argument("--ambient", action="store_true", help="profile 4 FPS world instead")
args = parser.parse_args()
if not 2 <= args.count <= 60:
    parser.error("use 2–60 inputs to fit between samples")
with tempfile.TemporaryDirectory() as d:
    cfg = Path(d) / "mochida"
    cfg.mkdir()
    interval = 1 if args.ambient else 20
    (cfg / "config.toml").write_text(
        f"fps = 4\ninterval = {interval}\nhistory = false\n"
    )
    env = dict(os.environ, XDG_CONFIG_HOME=d, XDG_DATA_HOME=d, MOCHIDA_TIMING="1")
    env.pop("WAYLAND_DISPLAY", None)
    app = sp.Popen([args.bin], env=env)
    try:
        measure(app.pid, args)
        if app.wait(timeout=5):
            raise RuntimeError("nonzero exit")
    finally:
        if app.poll() is None:
            app.terminate()
            app.wait(timeout=5)
