"""xvfb-run -a -s '-screen 0 1440x900x24' python3 scripts/residents.py /tmp/shots"""
from contextlib import ExitStack
import os
from pathlib import Path
import secrets
import subprocess as sp
import sys
import tempfile
import time
import tomllib

from PIL import Image


def require_xvfb():
    display = os.environ.get("DISPLAY", "")
    auth = Path(os.environ.get("XAUTHORITY", ""))
    if not (display.startswith(":") and display[1:].isdigit()
            and auth.match("xvfb-run.*/Xauthority")):
        raise SystemExit("Use xvfb-run with a private display")
    pid = int(Path(f"/tmp/.X{display[1:]}-lock").read_text())
    args = Path(f"/proc/{pid}/cmdline").read_bytes().decode().split("\0")
    if (Path(args[0]).name != "Xvfb" or args[1] != display
            or args[args.index("-auth") + 1] != str(auth)):
        raise SystemExit("Expected the private xvfb-run server")


def stop(child):
    if child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=4)
        except sp.TimeoutExpired:
            child.kill()
            child.wait()


def sleepers(root, stack, query):
    children = []
    for label in ("ash", "bay", "elm", "oak"):
        path = root / (label + query)
        path.symlink_to("/bin/sleep")
        child = sp.Popen([path, "90"])
        stack.callback(stop, child)
        deadline = time.monotonic() + 2
        while Path(f"/proc/{child.pid}/comm").read_text().strip() != path.name:
            assert time.monotonic() < deadline, "Sleeper did not start with expected name"
            time.sleep(.01)
        children.append(child)
    return sorted(children, key=lambda child: child.pid)


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], timeout=8).decode().strip()


def key(*keys):
    x("key", "--delay", 100, *keys)
    time.sleep(.2)


def title(image):
    return image.crop((50, 84, 264, 112)).tobytes()


def first_name(image):
    return image.crop((54, 212, 300, 250)).convert("L").point(
        lambda level: level < 110, "1"
    ).tobytes()


def exercise(out, app, config, query, children):
    win = x("search", "--sync", "--onlyvisible", "--name", "^mochida$").splitlines()[0]
    x("windowfocus", win)

    def grab(tag):
        time.sleep(.25)
        path = out / f"{tag}.png"
        sp.run(["scrot", "-o", "-w", win, str(path)], check=True, timeout=5)
        with Image.open(path) as image:
            assert image.size == (1280, 720), image.size
            return image.convert("RGB")

    def move(y):
        x("mousemove", "--window", win, 220, 2 * y)

    def copy_pid(expected):
        x("click", 3)
        key("p")
        copied = sp.check_output(["xclip", "-selection", "clipboard", "-o"], timeout=3)
        assert copied.strip() == str(expected.pid).encode(), (copied, expected.pid)

    first, second, third, target = children
    time.sleep(2)
    key("slash", *query, "Escape")
    move(115)
    listed = grab("residents-filtered")
    residents = title(listed)
    assert any(first_name(listed)), "Missing filtered row"
    x("click", 3)
    grab("residents-menu")
    key("Escape")
    copy_pid(first)

    x("mousedown", 1)
    try:
        time.sleep(.25)
        stop(first)
        deadline = time.monotonic() + 7
        while True:
            changed = grab("residents-held")
            assert title(changed) == residents, "Press opened inspector before release"
            if first_name(changed) != first_name(listed):
                break
            assert time.monotonic() < deadline, "Row never changed under held pointer"
    finally:
        x("mouseup", 1)
    assert title(grab("residents-released")) == residents, "Release opened inspector"
    copy_pid(second)

    key("space")
    frozen = grab("residents-frozen")
    stop(second)
    time.sleep(3)
    gone = grab("residents-frozen-gone")
    assert first_name(gone) == first_name(frozen), "Frozen row was replaced"
    x("click", 1)
    assert title(grab("residents-stale-click")) == residents, "Gone row opened inspector"
    key("space")
    live = grab("residents-live")
    assert first_name(live) != first_name(frozen), "Thaw did not show latest sample"
    copy_pid(third)

    move(136)
    x("click", 1)
    assert title(grab("residents-inspector")) != residents, "Live click did not inspect"
    key("v", "8", "0", "0")
    boot = Path("/proc/sys/kernel/random/boot_id").read_text().strip()
    start = int(Path(f"/proc/{target.pid}/stat").read_text().split()[21])
    deadline = time.monotonic() + 4
    while True:
        saved = tomllib.loads(config.read_text())
        if "watch" in saved:
            break
        assert time.monotonic() < deadline, "Preferences were not saved"
        time.sleep(.1)
    watches = saved["watch"]["lifetimes"]
    assert watches == [[boot, {"pid": target.pid, "start": start}]], watches
    key("F1")
    grab("residents-help")
    key("1", "q")
    assert app.wait(timeout=5) == 0
    print("PASS: held click, frozen departure, clipboard PIDs, inspector lifetime watch")


def main():
    require_xvfb()
    out = Path(sys.argv[1]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as directory, ExitStack() as stack:
        root = Path(directory)
        env = dict(os.environ, HOME=directory, DBUS_SESSION_BUS_ADDRESS="disabled:")
        env.pop("WAYLAND_DISPLAY", None)
        for name in ("CONFIG_HOME", "DATA_HOME", "CACHE_HOME", "STATE_HOME", "RUNTIME_DIR"):
            path = root / name
            path.mkdir(mode=0o700)
            env["XDG_" + name] = str(path)
        config = root / "CONFIG_HOME/mochida/config.toml"
        config.parent.mkdir(mode=0o700)
        config.write_text('sort = "pid"\nhistory = false\nreduced_motion = true\n')
        query = "mz" + secrets.token_hex(4)
        children = sleepers(root, stack, query)
        app = sp.Popen([os.environ.get("BIN", "target/release/mochida")], env=env)
        stack.callback(stop, app)
        exercise(out, app, config, query, children)


if __name__ == "__main__":
    main()
