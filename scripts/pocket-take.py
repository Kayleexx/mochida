"""Record the whole display, so a take can show two Mochida windows at once.

`take.py` grabs one window rectangle, which cannot show the pocket window: it
is a second top-level window. This script runs the same private display, opens
the pocket through the application's own key, places the two windows apart and
grabs the root window, the way a desktop capture would.

    python3 scripts/pocket-take.py OUT --seconds 10 --keys "1.0:k"

Pass --desktop_file FILE to open a real text document next to the pocket.

Writes take.mkv, windows.json (the evidence that these are two top-level
windows), frames.log and summary.json into OUT.
"""

import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess as sp
import sys
import tempfile
import time

from capture_display import start_display

args = sys.argv[1:]
out = Path(args.pop(0)).resolve()
options = {
    "seconds": "10",
    "settle": "12",
    "size": "1920x1080",
    "fps": "60",
    "config": "fps=60,pace=smooth,interval=1",
    "keys": "1.0:k",
    "binary": "target/release/mochida",
    "busy": "0",
    "pocket_at": "",
    "encoder": "x264",
    "desktop_file": "",
}
while args:
    flag = args.pop(0)
    if not flag.startswith("--"):
        sys.exit(f"unexpected argument {flag}")
    options[flag[2:]] = args.pop(0)

seconds = float(options["seconds"])
settle = float(options["settle"])
width, height = (int(v) for v in options["size"].split("x"))
rate = int(options["fps"])
binary = str(Path(options["binary"]).resolve())
out.mkdir(parents=True, exist_ok=True)
for stale in ("take.mkv", "frames.log", "app.log", "summary.json", "windows.json"):
    (out / stale).unlink(missing_ok=True)

priv = tempfile.mkdtemp(prefix="mochie-pocket-")
env = dict(
    os.environ,
    XDG_CONFIG_HOME=priv + "/cfg",
    XDG_DATA_HOME=priv + "/data",
    MOCHIDA_FRAME_TIMING="1",
)
env.pop("WAYLAND_DISPLAY", None)
env.pop("MOCHIDA_FRAME_TRACE", None)


def run(*cmd):
    return sp.check_output(cmd, env=env).decode()


def stop(proc):
    if proc is None or proc.poll() is not None:
        return
    proc.send_signal(signal.SIGTERM)
    try:
        proc.wait(timeout=10)
    except sp.TimeoutExpired:
        proc.kill()
        proc.wait(timeout=5)


def geometry(*target):
    values = {}
    for line in run("xdotool", "getwindowgeometry", "--shell", *target).splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            values[key.strip()] = value.strip()
    return {k: int(v) for k, v in values.items() if k in ("X", "Y", "WIDTH", "HEIGHT")}


def windows():
    """Every top-level window with a name, so the take can prove what it shows."""
    found = []
    for line in run("xdotool", "search", "--onlyvisible", "--name", ".").split():
        try:
            name = run("xdotool", "getwindowname", line).strip()
            geo = geometry(line)
        except sp.CalledProcessError:
            continue
        found.append({"id": line, "title": name, **geo})
    return found


xvfb = app = rec = editor = None
pads = []
try:
    xvfb = start_display(env, width, height)
    display = env["DISPLAY"]

    cfg_dir = Path(env["XDG_CONFIG_HOME"]) / "mochida"
    cfg_dir.mkdir(parents=True, exist_ok=True)
    prefs = {"width": width, "height": height}
    for pair in options["config"].split(","):
        if not pair.strip():
            continue
        key, value = pair.split("=", 1)
        prefs[key.strip()] = value.strip()
    lines = []
    for key, value in prefs.items():
        text = str(value)
        if text in ("true", "false") or text.replace(".", "").isdigit():
            lines.append(f"{key} = {text}")
        else:
            lines.append(f'{key} = "{text}"')
    (cfg_dir / "config.toml").write_text("\n".join(lines) + "\n")

    for _ in range(24):
        pads.append(sp.Popen(["sleep", "900"], env=env))
    for _ in range(int(options["busy"])):
        pads.append(sp.Popen(["sh", "-c", "while :; do :; done"], env=env))
    time.sleep(1)

    app_log = open(out / "app.log", "w")
    app = sp.Popen([binary], env=env, stdout=app_log, stderr=sp.STDOUT)
    win = run("xdotool", "search", "--sync", "--pid", str(app.pid)).splitlines()[0]
    run("xdotool", "windowmove", win, "0", "0")
    run("xdotool", "windowfocus", win)
    run("xdotool", "mousemove", "--window", win, str(width // 4), str(height * 3 // 5))
    time.sleep(2)
    sp.run(
        ["xdotool", "mousemove", "--window", win, str(width * 56 // 1000), str(height * 89 // 100)],
        env=env,
    )
    sp.run(["xdotool", "click", "1"], env=env)
    time.sleep(max(0.0, settle - 2))

    keys = []
    for item in options["keys"].split(","):
        if not item.strip():
            continue
        at, chord = item.split(":", 1)
        keys.append((float(at), chord))

    if options["desktop_file"]:
        editor_env = dict(
            env, GDK_BACKEND="x11", GTK_USE_PORTAL="0",
            GTK_THEME="Adwaita:dark", GSETTINGS_BACKEND="keyfile",
        )
        schema = "org.xfce.mousepad.preferences.view"
        for key, value in [
            ("color-scheme", "oblivion"),
            ("use-default-monospace-font", "false"),
            ("font-name", "Monospace 18"),
        ]:
            sp.run(["gsettings", "set", schema, key, value], env=editor_env, check=True)
        editor = sp.Popen(
            ["mousepad", "--disable-server", str(Path(options["desktop_file"]).resolve())],
            env=editor_env,
            stdout=sp.DEVNULL,
            stderr=sp.DEVNULL,
        )
        time.sleep(1)
        editor_win = run("xdotool", "search", "--onlyvisible", "--pid", str(editor.pid)).splitlines()[0]
        run("xdotool", "windowsize", editor_win, str(width * 2 // 3), str(height * 4 // 5))
        run("xdotool", "windowmove", editor_win, "120", "100")
        run("xdotool", "windowfocus", win)

    rec = sp.Popen(
        [
            "ffmpeg", "-v", "error", "-xerror",
            "-f", "x11grab", "-framerate", str(rate),
            "-video_size", f"{width}x{height}",
            "-draw_mouse", "1",
            "-i", f"{display}+0,0",
            "-t", f"{seconds}",
            *(
                ["-c:v", "h264_nvenc", "-preset", "p4", "-rc", "constqp",
                 "-qp", "0", "-pix_fmt", "yuv444p", "-surfaces", "8"]
                if options["encoder"] == "nvenc"
                else ["-c:v", "libx264", "-preset", "veryfast", "-qp", "0",
                      "-pix_fmt", "yuv444p"]
            ),
            str(out / "take.mkv"),
        ],
        env=env,
        stderr=open(out / "recorder.log", "w"),
    )

    observed = []
    started = time.time()
    while time.time() - started < seconds:
        now = time.time() - started
        for at, chord in list(keys):
            if now >= at:
                keys.remove((at, chord))
                if chord.startswith("click:"):
                    cx, cy = (int(v) for v in chord[6:].split("@"))
                    sp.run(["xdotool", "mousemove", "--window", win, str(cx), str(cy)], env=env)
                    sp.run(["xdotool", "click", "1"], env=env)
                else:
                    sp.run(["xdotool", "key", "--window", win, "--clearmodifiers", chord], env=env)
                time.sleep(0.6)
                # The pocket is placed once it exists, so the take frames it
                # beside the village instead of over it.
                for w in windows():
                    if "pocket" in w["title"] and options["pocket_at"]:
                        px, py = (int(v) for v in options["pocket_at"].split("@"))
                        sp.run(["xdotool", "windowmove", w["id"], str(px), str(py)], env=env)
                        observed = windows()
        time.sleep(0.02)
    if rec.wait(timeout=60) != 0:
        raise RuntimeError(f"Capture failed. See {out / 'recorder.log'}")
finally:
    stop(rec)
    stop(editor)
    stop(app)
    for pad in pads:
        stop(pad)
    stop(xvfb)
    if app is not None:
        try:
            app_log.close()
        except Exception:
            pass
    shutil.rmtree(priv, ignore_errors=True)

log = (out / "app.log").read_text().splitlines()
(out / "frames.log").write_text(
    "\n".join(line for line in log if line.startswith(("frame us", "collector us"))) + "\n"
)
(out / "windows.json").write_text(json.dumps({"config": options["config"], "keys": options["keys"], "windows": observed}, indent=2) + "\n")
probe = json.loads(
    sp.check_output(
        ["ffprobe", "-v", "error", "-count_frames", "-select_streams", "v:0",
         "-show_entries", "stream=nb_read_frames,r_frame_rate,width,height",
         "-show_entries", "format=duration", "-of", "json", str(out / "take.mkv")]
    ).decode()
)
stream = probe["streams"][0]
summary = {
    "take": str(out / "take.mkv"),
    "size": f'{stream["width"]}x{stream["height"]}',
    "recorder_fps": rate,
    "frames": int(stream["nb_read_frames"]),
    "duration": float(probe["format"]["duration"]),
    "binary_sha256": hashlib.sha256(Path(binary).read_bytes()).hexdigest(),
    "grabbed": "root window of the display",
    "windows": [w["title"] for w in observed],
}
(out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
print(json.dumps(summary))
