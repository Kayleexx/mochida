"""Drive the village's cosmetic layer under Xvfb and record real evidence.

  xvfb-run -a -s '-screen 0 1440x900x24' python3 scripts/village.py OUTDIR

Captures stills for the care panel, petting, a treat, the ball and a bell
gathering, then records a short clip of creatures walking and being petted.
Every interaction is cosmetic; the script never signals a process.
"""
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time

out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
binary = os.environ.get("BIN", "target/release/mochida")


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)]).strip().decode()


def key(*keys):
    x("key", "--delay", "140", *keys)
    time.sleep(0.35)


with tempfile.TemporaryDirectory() as home:
    env = dict(os.environ, XDG_CONFIG_HOME=home + "/cfg", XDG_DATA_HOME=home, MOCHIDA_TIMING="1")
    env.pop("WAYLAND_DISPLAY", None)
    # A stable population so creatures exist to interact with.
    children = [sp.Popen(["sleep", "600"]) for _ in range(60)]
    app = sp.Popen([binary], env=env)
    try:
        win = sp.check_output(
            ["xdotool", "search", "--sync", "--name", "^mochida$"], timeout=8
        ).decode().splitlines()[0]
        x("windowfocus", win)
        time.sleep(3)
        grab = lambda tag: sp.run(["scrot", "-o", "-w", win, str(out / f"{tag}.png")], check=True)
        grab("village-before")

        # Let autonomous routines show themselves over a few seconds.
        time.sleep(6)
        grab("village-walking")

        def care(row):
            # The popover is opened by the caller; the digit runs the action and
            # closes it again (Pet excepted, which stays armed).
            key(str(row + 1))
            time.sleep(0.4)

        # Care panel, pet tool, then pet three creatures.
        key("o")
        grab("care-panel")
        care(0)
        grab("pet-tool")
        # Sweep the meadow band so at least one click lands on a resident.
        spots = [(300, 470), (360, 520), (420, 480), (470, 540), (520, 500),
                 (560, 560), (610, 520), (660, 570), (300, 570), (380, 600)]
        for spot in spots:
            x("mousemove", "--window", win, *spot)
            time.sleep(0.35)
            x("click", 1)
            time.sleep(0.2)
            grab(f"pet-{spot[0]:03d}-{spot[1]:03d}")
        key("Escape")

        # Treat and ball.
        x("mousemove", "--window", win, 520, 340)
        key("o")
        care(1)
        grab("treat")
        time.sleep(2)
        grab("treat-eaten")
        key("o")
        care(2)
        grab("ball")
        key("o")
        care(3)
        time.sleep(2.5)
        grab("bell-gather")

        # A second treat at a different meadow point has to land under the
        # pointer, not on the first one's spot.
        x("mousemove", "--window", win, 700, 430)
        time.sleep(0.3)
        key("o")
        care(1)
        grab("treat-second")

        # Nighttime ambience, then a short recording of motion and petting.
        key("n")
        grab("night")
        key("1")
        record = sp.Popen(
            [
                "ffmpeg",
                "-y",
                "-loglevel",
                "error",
                "-f",
                "x11grab",
                "-video_size",
                "1280x720",
                "-i",
                os.environ["DISPLAY"],
                "-t",
                "18",
                "-r",
                "12",
                "-pix_fmt",
                "yuv420p",
                str(out / "village.mp4"),
            ]
        )
        time.sleep(2)
        key("Escape")
        key("o")
        care(0)
        for spot in [(330, 500), (420, 470), (500, 540), (580, 500), (650, 560)]:
            x("mousemove", "--window", win, *spot)
            time.sleep(0.4)
            x("click", 1)
            time.sleep(1.2)
        record.wait(timeout=40)
        key("Escape")
    finally:
        if app.poll() is None:
            app.terminate()
            app.wait(timeout=5)
        for child in children:
            child.terminate()
            child.wait()
print("captured", sorted(p.name for p in out.iterdir()))
