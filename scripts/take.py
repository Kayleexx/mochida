"""Record one native take of the Mochida window on a private X display.

Everything runs on its own Xvfb display with private config and data
directories, so the take contains only the application window: no desktop, no
notifications, no other windows. The recorder grabs the exact window rectangle
at a constant frame rate and writes both the encoded take and the application's
own frame timings next to it.

    python3 scripts/take.py OUT --seconds 12 --size 1920x1080 --fps 60 \
        --config fps=60,pace=smooth,interval=1 \
        --keys "0.5:r,1.0:space" [--settle 45]

Arguments:
  OUT                directory to write into (take.mkv, frames.log, summary.json)
  --seconds N        how long to record
  --settle N         seconds to let the app accumulate history before recording
  --size WxH         window size
  --fps N            recorder frame rate (application fps is set through --config)
  --config k=v,...   preferences written to config.toml before launch
  --keys "t:key,..." key presses (xdotool names) at second offsets from the
                     start of the recording; `t:click:X@Y` clicks a point and
                     `t:move:X@Y` only points at one
  --binary PATH      application binary (default target/release/mochida)
  --trace FILE       save a presented-frame trace; enables a resident click
                     by passing `TIME:resident` in --keys
  --busy N           busy worker processes started alongside the quiet ones
  --spawn "t:N,..." start N busy workers at second offset t of the recording
  --kill T           stop every worker started with --spawn at second T
  --mouse 1          draw the pointer into the take (default 0, a clean frame)
  --keys also accepts `t:type:text` to type into a focused field

The script owns every process it starts and stops all of them before it exits.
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
    "seconds": "12",
    "settle": "0",
    "size": "1920x1080",
    "fps": "60",
    "config": "fps=60,pace=smooth,interval=1",
    "keys": "",
    "binary": "target/release/mochida",
    "busy": "0",
    "trace": "",
    "spawn": "",
    "kill": "",
    "mouse": "0",
    "encoder": "x264",
    "audio": "",
    "extra": "",
    "notifications": "",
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
for stale in ("take.mkv", "frames.log", "app.log", "summary.json"):
    (out / stale).unlink(missing_ok=True)

priv = tempfile.mkdtemp(prefix="mochie-take-")
env = dict(
    os.environ,
    XDG_CONFIG_HOME=priv + "/cfg",
    XDG_DATA_HOME=priv + "/data",
    MOCHIDA_FRAME_TIMING="1",
)
env.pop("WAYLAND_DISPLAY", None)
env.pop("MOCHIDA_FRAME_TRACE", None)
if options["audio"]:
    # The application synthesises its own bells and ambience through ALSA. A
    # private ALSA configuration routes that playback into a raw file, so a
    # take can carry the sound the village actually made instead of silence.
    conf = Path(priv) / "asound.conf"
    conf.write_text(
        'pcm.!default {\n  type file\n  slave.pcm "null"\n'
        f'  file "{out / options["audio"]}"\n  format "raw"\n}}\n'
        'pcm.null {\n  type null\n}\n'
    )
    env["ALSA_CONFIG_PATH"] = str(conf)
if options["trace"]:
    env["MOCHIDA_FRAME_TRACE"] = str((out / options["trace"]).resolve())


def run(*cmd, **kw):
    return sp.check_output(cmd, env=env, **kw).decode()


def actor_point():
    """Aim at a currently visible single resident using presented pixels."""
    trace = out / options["trace"]
    with trace.open("rb") as stream:
        stream.seek(max(0, trace.stat().st_size - 65536))
        lines = stream.read().splitlines()
    for line in reversed(lines[1:]):
        try:
            frame = json.loads(line)
        except ValueError:
            continue
        scale = frame["output"][2]
        choices = []
        for actor in frame["a"]:
            if actor["count"] != 1 or actor["life"] != 1 or not actor["visible"]:
                continue
            l, t, r, b = actor["visible"]
            x, y = (l + r) * scale // 2, (t + b) * scale // 2
            if width // 4 < x < width * 3 // 4 and height // 3 < y < height * 4 // 5:
                choices.append((x, y))
        if choices:
            return min(choices, key=lambda pos: abs(pos[0] - width // 2))
        break
    raise RuntimeError("No visible single resident in the latest frame trace")


def cpu_seconds(pid):
    try:
        fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    except FileNotFoundError:
        return None
    return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")


def stop(proc):
    if proc is None or proc.poll() is not None:
        return
    proc.send_signal(signal.SIGTERM)
    try:
        proc.wait(timeout=10)
    except sp.TimeoutExpired:
        proc.kill()
        proc.wait(timeout=5)


xvfb = app = rec = notifier = None
pads = []
try:
    xvfb = start_display(env, width, height)
    display = env["DISPLAY"]
    if options["notifications"]:
        notifier = sp.Popen(["dunst", "-config", options["notifications"]], env=env)
        sp.run(
            ["gdbus", "wait", "--session", "--timeout", "5", "org.freedesktop.Notifications"],
            env=env, check=True,
        )

    # Preferences are written before the first launch so the very first frame
    # already runs at the requested cadence.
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
    lines = [line for line in lines if line]
    if options["extra"]:
        # A table this script does not model, such as the watch rules, is
        # appended verbatim so a take can start from a real configuration.
        lines.append(Path(options["extra"]).read_text().rstrip())
    (cfg_dir / "config.toml").write_text("\n".join(lines) + "\n")

    # A quiet, steady population so the village has residents to draw, plus a
    # few genuinely busy workers so the village shows work as well as rest.
    for _ in range(24):
        pads.append(sp.Popen(["sleep", "900"], env=env))
    for _ in range(int(options["busy"])):
        pads.append(
            sp.Popen(
                ["sh", "-c", "while :; do :; done"],
                env=env,
                stdout=sp.DEVNULL,
                stderr=sp.DEVNULL,
            )
        )
    time.sleep(1)

    app_log = open(out / "app.log", "w")
    app = sp.Popen([binary], env=env, stdout=app_log, stderr=sp.STDOUT)
    win = run("xdotool", "search", "--sync", "--pid", str(app.pid)).splitlines()[0]
    run("xdotool", "windowfocus", win)
    run("xdotool", "mousemove", "--window", win, str(width // 4), str(height * 3 // 5))
    geometry = {}
    for line in run("xdotool", "getwindowgeometry", "--shell", win).splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            geometry[key.strip()] = value.strip()
    x, y = int(geometry["X"]), int(geometry["Y"])
    w, h = int(geometry["WIDTH"]), int(geometry["HEIGHT"])
    if (w, h) != (width, height):
        sys.exit(f"window is {w}x{h}, expected {width}x{height}")
    # The first launch shows its field-notes card; a click on open meadow
    # dismisses it through the application's own action, so the take starts on
    # a clean village rather than a hint box.
    time.sleep(2)
    # The first-launch card's own "Got it" button, so the take opens on a clean
    # village. Its rectangle scales with the window; 5.6% x, 89% y lands on it.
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

    rec_log = out / "recorder.log"
    rec = sp.Popen(
        [
            "ffmpeg",
            "-v", "error", "-xerror",
            "-f", "x11grab",
            "-framerate", str(rate),
            "-video_size", f"{w}x{h}",
            "-draw_mouse", options["mouse"],
            "-i", f"{display}+{x},{y}",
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
    spawns = []
    for item in options["spawn"].split(","):
        if item.strip():
            at, count = item.split(":", 1)
            spawns.append((float(at), int(count)))

    def start_workers(n):
        for _ in range(n):
            pads.append(
                sp.Popen(
                    ["sh", "-c", "while :; do :; done"],
                    env=env,
                    stdout=sp.DEVNULL,
                    stderr=sp.DEVNULL,
                )
            )

    kill_at = float(options["kill"]) if options["kill"] else None
    spawned = []
    app_cpu_at_start = cpu_seconds(app.pid)
    started = time.monotonic()
    capture_epoch = time.time()
    recorder_cpu = app_cpu = measured_seconds = None
    while time.monotonic() - started < seconds:
        now = time.monotonic() - started
        observed_cpu = cpu_seconds(rec.pid)
        if observed_cpu is not None:
            recorder_cpu, measured_seconds = observed_cpu, now
            observed_app = cpu_seconds(app.pid)
            if observed_app is not None and app_cpu_at_start is not None:
                app_cpu = observed_app - app_cpu_at_start
        for at, chord in list(keys):
            if now >= at:
                keys.remove((at, chord))
                if chord.startswith("type:"):
                    sp.run(["xdotool", "type", "--delay", "60", chord[5:]], env=env)
                elif chord.startswith("move:"):
                    cx, cy = (int(v) for v in chord[5:].split("@"))
                    sp.run(["xdotool", "mousemove", "--window", win, str(cx), str(cy)], env=env)
                elif chord == "resident":
                    if not options["trace"]:
                        raise ValueError("resident action requires --trace")
                    cx, cy = actor_point()
                    run("xdotool", "mousemove", "--window", win, str(cx), str(cy), "click", "1")
                elif chord.startswith("click:"):
                    cx, cy = (int(v) for v in chord[6:].split("@"))
                    sp.run(["xdotool", "mousemove", "--window", win, str(cx), str(cy)], env=env)
                    sp.run(["xdotool", "click", "1"], env=env)
                else:
                    sp.run(["xdotool", "key", "--window", win, "--clearmodifiers", chord], env=env)
        for at, count in list(spawns):
            if now >= at:
                spawns.remove((at, count))
                start_workers(count)
                spawned.extend(pads[-count:])
        if kill_at is not None and now >= kill_at and spawned:
            for worker in spawned:
                stop(worker)
            spawned = []
        time.sleep(0.02)
    status = Path(f"/proc/{app.pid}/status").read_text().splitlines()
    peak_rss = next((int(line.split()[1]) for line in status if line.startswith("VmHWM:")), None)
    if rec.wait(timeout=60) != 0:
        raise RuntimeError(f"Capture failed. See {out / 'recorder.log'}")
finally:
    stop(rec)
    stop(app)
    stop(notifier)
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
(out / "frames.log").write_text("\n".join(line for line in log if line.startswith(("frame us", "collector us"))) + "\n")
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
    "seconds_requested": seconds,
    "settle": settle,
    "config": options["config"],
    "keys": options["keys"],
    "binary_sha256": hashlib.sha256(Path(binary).read_bytes()).hexdigest(),
    "capture_epoch": capture_epoch,
    "cpu_measurement_seconds": measured_seconds,
    "recorder_cpu_seconds": recorder_cpu,
    "application_cpu_seconds": app_cpu,
    "application_peak_rss_kib": peak_rss,
}
(out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
print(json.dumps(summary))
