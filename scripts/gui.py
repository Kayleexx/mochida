"""Run under xvfb-run -a -s '-screen 0 1440x900x24'. Outputs real screenshots."""
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time
import tomllib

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
        x("mousemove","--window",win,116,628)
        x("click",1)
        grab("guide")
        assert (Path(d)/"mochida/guide-seen").exists()
        key("Escape")
        x("mousemove","--window",win,490,30)
        x("click",1)
        grab("cpu")
        key("Escape")
        for k,name in [("2","applications"),("b","processes"),("b","services"),("e","resources"),("z","why"),("8","preferences"),("9","watches"),("exclam","away")]:
            key(k)
            grab(name)
            if k=="z":
                key("i")
                grab("health-evidence")
        key("2","b","a","space")
        grab("frozen")
        key("space","m","d")
        grab("dense")
        key("d","j")
        grab("past")
        key("1")
        key("slash","m","o","c","h","i","d","a")
        grab("search")
        key("Return")
        grab("inspector")
        key("2")
        x("mousemove","--window",win,925,97)
        x("click",1)
        time.sleep(.6)
        x("mousemove","--window",win,420,222)
        x("click",1)
        time.sleep(.8)
        key("v","9")
        grab("lifetime")
        key("8","0","0")
        config = Path(d)/"cfg/mochida/config.toml"
        for _ in range(30):
            if config.exists():
                break
            time.sleep(.1)
        settings = tomllib.loads(config.read_text())
        lifetimes = settings["watch"]["lifetimes"]
        assert lifetimes, "watching a process records a lifetime entry"
        boot, watched = lifetimes[0]
        assert isinstance(boot, str) and boot
        assert isinstance(watched["pid"], int) and watched["pid"] >= 1
        assert isinstance(watched["start"], int) and watched["start"] >= 0
        assert settings["width"] == 1280 and settings["height"] == 720
        key("1","slash","m","o","c","h","i","d","a","Return")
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
        for k in ["2","3","4","6","F1","e","z","8","9"]:
            key(k)
            grab("narrow-"+k)
            if k=="z":
                key("i")
                grab("narrow-health-evidence")
        key("1","q")
        assert p.wait(timeout=4)==0
    finally:
        if p.poll() is None:
            p.terminate()
            p.wait(timeout=5)
