"""Detached pocket checks. Only run inside xvfb-run; see docs/performance.md."""

import argparse
from contextlib import contextmanager
import os
from pathlib import Path
from statistics import median
import subprocess as sp
import tempfile
import time


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], timeout=6).decode().strip()


def key(*keys):
    x("key", "--delay", 100, *keys)
    time.sleep(.25)


def wait_for(ready):
    for _ in range(100):
        if ready():
            return
        time.sleep(.05)
    raise RuntimeError(f"timeout waiting at line {ready.__code__.co_firstlineno}")


@contextmanager
def process(*command, **opts):
    p = sp.Popen(command, **opts)
    try:
        yield p
    finally:
        if p.poll() is None:
            p.terminate()
            p.wait(timeout=5)


def measure(pid, label, seconds):
    root = Path("/proc") / str(pid)

    def ticks():
        fields = (root / "stat").read_text().rsplit(")", 1)[1].split()
        return sum(map(int, fields[11:13]))

    time.sleep(2)
    start, before = time.monotonic(), ticks()
    rss = []
    pss = []
    for _ in range(seconds):
        time.sleep(1)
        mem = (root / "smaps_rollup").read_text()
        rss.append(int(mem.split("Rss:")[1].split()[0]))
        pss.append(int(mem.split("Pss:")[1].split()[0]))
    elapsed = time.monotonic() - start
    cpu = 100 * (ticks() - before) / os.sysconf("SC_CLK_TCK") / elapsed
    print(f"{label}: {elapsed:.1f}s CPU {cpu:.2f}% RSS {median(rss)} PSS {median(pss)} KiB", flush=True)


def x11(args, env):
    with process(args.bin, env=env) as app:
        main = x("search", "--sync", "--onlyvisible", "--name", "^mochida$")
        x("windowfocus", main)
        time.sleep(1)
        if args.seconds:
            measure(app.pid, "main", args.seconds)
        geometry = x("getwindowgeometry", "--shell", main)
        key("k")
        pocket = x("search", "--sync", "--onlyvisible", "--name", "^mochida pocket$")
        assert pocket != main and geometry == x("getwindowgeometry", "--shell", main)
        if args.seconds:
            measure(app.pid, "main + pocket", args.seconds)
        if args.shot:
            sp.run(["scrot", "-w", pocket, "-o", args.shot], check=True)
        x("windowfocus", pocket)
        key("h")
        if args.seconds:
            measure(app.pid, "both resting", args.seconds)
        key("h")
        x("mousemove", "--window", pocket, 50, 50, "click", 1)
        x("windowfocus", pocket)
        key("Escape")
        assert sp.run(["xdotool", "search", "--name", "^mochida pocket$"]).returncode == 1
        x("windowfocus", main)
        key("k", "k", "c")
        assert "WIDTH=288" in x("getwindowgeometry", "--shell", main)
        key("c")
        assert geometry == x("getwindowgeometry", "--shell", main)
        key("q")
        assert app.wait(timeout=5) == 0
        print("X11: separate surface, sleep/wake, click, close/reopen, compact restore")


def wayland(args, env, root):
    env.update(XDG_RUNTIME_DIR=str(root), WAYLAND_DISPLAY="pocket-test")
    with process("weston", "-B", "x11", "--renderer=pixman", "--shell=kiosk-shell.so",
                 "--no-config", "--width=1280", "--height=720", "-S", "pocket-test",
                 "--log=" + str(root / "weston.log"), env=env):
        wait_for(lambda: (root / "pocket-test").is_socket())
        env.pop("DISPLAY")
        env["WAYLAND_DEBUG"] = "1"
        trace = root / "trace"
        with trace.open("w") as log, process(args.bin, env=env, stderr=log) as app:
            wait_for(lambda: trace.read_text().count(".commit(") > 3)
            x("mousemove", 400, 200, "click", 1)
            key("Escape", "1", "k")
            wait_for(lambda: 'set_title("mochida pocket")' in trace.read_text())
            lines = trace.read_text().splitlines()
            title = next(line for line in lines if 'set_title("mochida pocket")' in line)
            role = title.split(".set_title")[0].split()[-1]
            create = next(line for line in lines if ".get_toplevel(new id " + role in line)
            surface = create.split(".get_toplevel")[0].split()[-1]
            link = next(line for line in lines if ".get_xdg_surface(new id " + surface in line)
            obj = link.split(", ")[-1].split(")")[0]
            commits = obj + ".commit("
            wait_for(lambda: trace.read_text().count(commits) >= 5)
            start, before = time.monotonic(), trace.read_text().count(commits)
            time.sleep(1.2)
            updates = trace.read_text().count(commits) - before
            assert 0 < updates <= 8 * (time.monotonic() - start) + 2, updates
            key("h")
            time.sleep(.5)
            count = trace.read_text().count(commits)
            time.sleep(1.2)
            assert trace.read_text().count(commits) == count
            key("h")
            wait_for(lambda: trace.read_text().count(commits) > count)
            key("k")
            wait_for(lambda: obj + ".destroy(" in trace.read_text())
            key("q")
            assert app.wait(timeout=5) == 0
            print("Weston: detached toplevel commits, rest, wake, destroy, main exit")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", default="target/release/mochida")
    parser.add_argument("--seconds", type=int, default=0, help="seconds per X11 measurement")
    parser.add_argument("--shot", help="optional X11 mascot pocket screenshot")
    parser.add_argument("--wayland", action="store_true", help="use nested Weston instead")
    options = parser.parse_args()
    if options.seconds < 0:
        parser.error("--seconds must not be negative")
    if not Path(os.environ.get("XAUTHORITY", "")).parent.name.startswith("xvfb-run."):
        parser.error("run inside xvfb-run -a")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        cfg = root / "mochida"
        cfg.mkdir()
        (cfg / "config.toml").write_text(
            "history = true\nfps = 4\ncompanion_fps = 8\nadaptive = true\n"
        )
        env = dict(os.environ, XDG_CONFIG_HOME=tmp, XDG_DATA_HOME=tmp)
        env.pop("WAYLAND_DISPLAY", None)
        env.pop("WAYLAND_SOCKET", None)
        if options.wayland:
            wayland(options, env, root)
        else:
            x11(options, env)
