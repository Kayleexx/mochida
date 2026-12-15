"""Run under xvfb-run -a -s '-screen 0 1440x900x24'. Outputs real screenshots."""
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
    x("key", "--delay", "120", *keys)
    time.sleep(.3)

def grab(tag):
    time.sleep(.25)
    sp.run(["scrot", "-o", "-w", win, str(out / (tag + ".png"))], check=True)

with tempfile.TemporaryDirectory() as d:
    env = dict(os.environ, XDG_CONFIG_HOME=d+"/cfg", XDG_DATA_HOME=d, MOCHIDA_TIMING="1")
    env.pop("WAYLAND_DISPLAY", None)
    p = sp.Popen([binary], env=env)
    try:
        win = sp.check_output(["xdotool","search","--sync","--name","^mochida$"],timeout=6).decode().splitlines()[0]
        x("windowfocus", win)
        x("mousemove", "16", "160")
        time.sleep(2)
        grab("world")
        key("slash","m","o","c","h","i","d","a")
        grab("search")
        key("Return")
        grab("inspector")
        key("i")
        grab("details")
        key("i")
        key("Escape","2","Down","x")
        grab("tree")
        for _ in range(6):
            x("key","--delay","80","1","2","3","4","5","6","7","1","r","r")
        key("1")
        for k,name in [("3","petdex"),("4","journal"),("5","packs"),("6","settings"),("7","events")]:
            key(k)
            grab(name)
        key("4","Return")
        grab("entry")
        key("Escape","u")
        grab("days")
        key("y")
        grab("awards")
        key("F1")
        grab("help")
        key("1","r","Left","space","v")
        grab("replay")
        key("r","0","n")
        time.sleep(1.5)
        grab("lanterns")
        key("l","m")
        x("windowsize",win,903,575)
        grab("night")
        x("mousemove","--window",win,356,548)
        x("click",1)
        grab("mouse")
        key("1","c")
        grab("companion")
        key("Escape","1")
        x("windowsize",win,450,285)
        for k in ["2","3","4","6","F1"]:
            key(k)
            grab("narrow-"+k)
        key("1","q")
        assert p.wait(timeout=4)==0
    finally:
        if p.poll() is None:
            p.terminate()
            p.wait(timeout=5)
