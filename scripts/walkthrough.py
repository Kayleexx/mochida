"""Capture actual X11 input and animation in a private 1280x720 Xvfb."""
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time

def x(*args):
    sp.run(["xdotool", *map(str,args)], check=True)

def key(k,delay=1.4):
    x("key", k)
    time.sleep(delay)

if not os.environ.get("XAUTHORITY","").startswith("/tmp/xvfb-run."):
    sys.exit("Run inside xvfb-run -a -s '-screen 0 1280x720x24'")

with tempfile.TemporaryDirectory() as d:
    env=dict(os.environ, XDG_CONFIG_HOME=d+"/config", XDG_DATA_HOME=d+"/data")
    env.pop("WAYLAND_DISPLAY",None)
    app=sp.Popen(["target/release/mochida"],env=env)
    try:
        win=sp.check_output(["xdotool","search","--sync","--name","^mochida$"],timeout=6).decode().splitlines()[0]
        x("windowfocus",win)
        x("mousemove",25,160)
        time.sleep(1.2)
        video=sp.Popen(["ffmpeg","-loglevel","error","-n","-f","x11grab",
                        "-video_size","1280x720","-framerate","20","-i",os.environ["DISPLAY"],
                        "-c:v","libx264","-threads","2","-preset","veryfast","-crf","17",
                        "-pix_fmt","yuv420p","-movflags","+faststart",str(Path(sys.argv[1]))],stdin=sp.PIPE)
        try:
            time.sleep(2.4)
            x("mousemove",640,463)
            time.sleep(.55)
            x("click",1)
            time.sleep(2)
            key("i",1.9)
            key("v",.8)
            key("Escape",.3)
            key("Escape",.2)
            x("mousemove",40,130)
            key("0",.4)
            key("2")
            key("b")
            key("t")
            key("space")
            key("o")
            key("Escape",.4)
            key("space",.5)
            key("e",2)
            key("z",2)
            key("i",2)
            key("9")
            key("exclam",2)
            key("3",1.7)
            key("4",2)
            key("r",.6)
            key("space",2.2)
            key("r",.4)
            key("n",4)
        finally:
            video.communicate(b"q",timeout=8)
            assert video.returncode==0
        key("q",.1)
        assert app.wait(timeout=5)==0
    finally:
        if app.poll() is None: app.terminate()
        app.wait(timeout=4)
