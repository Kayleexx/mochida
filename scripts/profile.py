"""Linux release sample. For GUI use xvfb-run -a; all child workloads are private."""
import argparse
import os
from pathlib import Path
import subprocess as sp
from tempfile import TemporaryDirectory
from statistics import median
import time

parser=argparse.ArgumentParser()
parser.add_argument("--seconds",type=int,default=30)
parser.add_argument("--target",type=int,default=300)
parser.add_argument("--bin",default="target/release/mochida")
parser.add_argument("--mode",choices=["headless","gui","eco","pocket","burst","rest","all"],default="all")
args=parser.parse_args()
hz=os.sysconf("SC_CLK_TCK")
def count():
    return len(list(Path("/proc").glob("[0-9]*")))

def read(root):
    times=(root/"stat").read_text().rsplit(")",1)[1].split()
    return time.monotonic(),sum(map(int,times[11:13]))/hz

def run(mode):
    with TemporaryDirectory() as d:
        flags={"headless":["--headless"],"gui":[],"eco":["--low-power"],"pocket":["--companion"],"burst":[],"rest":[]}
        env=dict(os.environ,XDG_CONFIG_HOME=d+"/conf",XDG_DATA_HOME=d,MOCHIDA_TIMING="1")
        env.pop("WAYLAND_DISPLAY",None)
        p=sp.Popen([args.bin,*flags[mode]],env=env,stdout=sp.DEVNULL)
        root=Path("/proc")/str(p.pid)
        try:
            time.sleep(3)
            if mode=="rest":
                sp.run(["xdotool","search","--name","^mochida$","windowfocus","key","h"],check=True)
                time.sleep(2)
            t,c=read(root)
            mem=[]
            pss=[]
            for _ in range(args.seconds):
                if mode=="burst":
                    burst=[sp.Popen(["sleep","0.5"]) for _ in range(12)]
                time.sleep(1)
                if mode=="burst":
                    for child in burst: child.wait()
                data=(root/"smaps_rollup").read_text()
                mem.append(int(data.split("Rss:")[1].split()[0]))
                pss.append(int(data.split("Pss:")[1].split()[0]))
            end,cpu=read(root)
            peak=(root/"status").read_text().split("VmHWM:")[1].split()[0]
            disk=sum(f.stat().st_size for f in Path(d).rglob("*") if f.is_file())
            print(f"{mode} n={count()} {end-t:.1f}s cpu={100*(cpu-c)/(end-t):.2f}% rss={median(mem)} pss={median(pss)} HWM={peak} KiB db={disk}B",flush=True)
        finally:
            if p.poll() is None:p.terminate()
            p.wait(timeout=4)

children=[]
try:
    for _ in range(min(220,max(0,args.target-count()-1))):
        children.append(sp.Popen(["sleep",str(args.seconds*5+120)]))
    for mode in (["headless","gui","eco","pocket","burst"] if args.mode=="all" else [args.mode]):
        run(mode)
finally:
    for child in children:
        if child.poll() is None:child.terminate()
        child.wait()
