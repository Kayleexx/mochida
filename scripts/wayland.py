"""Exercise native Wayland surfaces and input on Weston nested under Xvfb."""
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time

out = Path(sys.argv[1])
out.mkdir(parents=True,exist_ok=True)
with tempfile.TemporaryDirectory() as d:
    env=dict(os.environ,XDG_RUNTIME_DIR=d,WAYLAND_DISPLAY="mochida-test",
             XDG_CONFIG_HOME=d+"/config",XDG_DATA_HOME=d+"/data")
    weston=sp.Popen(["weston","-B","x11","--renderer=pixman","--shell=kiosk-shell.so",
                     "--no-config","--width=1280","--height=720","-S","mochida-test",
                     "--log="+d+"/log"],env=env)
    try:
        for _ in range(60):
            if Path(d+"/mochida-test").is_socket():break
            time.sleep(.05)
        sp.run(["wayland-info"],check=True,stdout=sp.DEVNULL,env=env)
        env.pop("DISPLAY",None)
        env["WAYLAND_DEBUG"]="1"
        with open(d+"/trace","w") as f:
            app=sp.Popen(["target/release/mochida"],env=env,stderr=f)
            try:
                time.sleep(2)
                trace=Path(d+"/trace").read_text()
                assert trace.count(".commit(")>3,trace[-600:]
                sp.run(["xdotool","mousemove","400","200","click","1","key","Escape","1"],check=True)
                time.sleep(.5)
                sp.run(["scrot","-a","0,0,1280,720","-o",str(out/"wayland.png")],check=True)
                sp.run(["xdotool","key","--delay","200","2","3","4","r","Escape","1","q"],check=True)
                assert app.wait(timeout=5)==0
                print("Wayland commits:",trace.count(".commit("))
            finally:
                if app.poll() is None:app.terminate()
                app.wait(timeout=4)
    finally:
        weston.terminate()
        weston.wait(timeout=4)
