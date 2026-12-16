"""Linux release sample on a native Wayland session or under Xvfb."""
import argparse
import os
from pathlib import Path
import subprocess as sp
import sqlite3
from tempfile import TemporaryDirectory
from statistics import median
import time

parser=argparse.ArgumentParser()
parser.add_argument("--seconds",type=int,default=30)
parser.add_argument("--target",type=int,default=300)
parser.add_argument("--watches",action="store_true")
parser.add_argument("--wayland", action="store_true", help="use the current Wayland compositor")
parser.add_argument("--bin",default="target/release/mochida")
parser.add_argument("--mode",choices=["headless","gui","eco","pocket","burst","rest","all"],default="all")
args=parser.parse_args()
if args.wayland and not os.environ.get("WAYLAND_DISPLAY"):
    parser.error("--wayland requires WAYLAND_DISPLAY")
if args.wayland and args.mode == "rest":
    parser.error("the rest scenario uses X11 input automation")
hz=os.sysconf("SC_CLK_TCK")
def count():
    return len(list(Path("/proc").glob("[0-9]*")))

def read(root):
    times=(root/"stat").read_text().rsplit(")",1)[1].split()
    return time.monotonic(),sum(map(int,times[11:13]))/hz

def threads(root):
    return {(task/"comm").read_text().strip():read(task)[1] for task in (root/"task").iterdir()}

def run(mode):
    with TemporaryDirectory() as d:
        flags={"headless":["--headless"],"gui":[],"eco":["--low-power"],"pocket":["--companion"],"burst":[],"rest":[]}
        env=dict(os.environ,XDG_CONFIG_HOME=d+"/conf",XDG_DATA_HOME=d,MOCHIDA_TIMING="1")
        env.pop("DISPLAY" if args.wayland else "WAYLAND_DISPLAY", None)
        if args.watches:
            config=Path(d)/"conf/mochida/config.toml"
            config.parent.mkdir(parents=True)
            boot=Path("/proc/sys/kernel/random/boot_id").read_text().strip()
            rules=[]
            for child in children[:16]:
                start=Path(f"/proc/{child.pid}/stat").read_text().rsplit(")",1)[1].split()[19]
                rules.append(f'["{boot}", {{pid={child.pid},start={start}}}]')
            if not rules:
                raise RuntimeError("raise --target to include private sleepers")
            config.write_text("[watch]\npressure=true\nlifetimes=["+",".join(rules)+"]\n")
            sp.run([args.bin,"config","validate"],env=env,check=True)
        p=sp.Popen([args.bin,*flags[mode]],env=env,stdout=sp.DEVNULL)
        root=Path("/proc")/str(p.pid)
        try:
            time.sleep(3)
            if mode=="rest":
                sp.run(["xdotool","search","--onlyvisible","--name","^mochida$","windowfocus","--sync"],check=True,timeout=4)
                sp.run(["xdotool","key","h"],check=True)
                time.sleep(2)
            t,c=read(root)
            workers=threads(root)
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
            print("Thread %:",{name:round(100*(value-workers[name])/(end-t),3)
                               for name,value in threads(root).items() if name in workers})
            peak=(root/"status").read_text().split("VmHWM:")[1].split()[0]
            disk=sum(f.stat().st_size for f in Path(d).rglob("*") if f.is_file())
            if mode=="rest" and args.seconds>=15:
                with sqlite3.connect(f"file:{d}/mochida/history.sqlite3?mode=ro",uri=True) as db:
                    stamps=[row[0] for row in db.execute("select stamp from frames order by id desc limit 3")]
                if len(stamps)<3 or not all(4<=a-b<=6 for a,b in zip(stamps,stamps[1:])):
                    raise RuntimeError("rest sampling cadence not confirmed")
                print("rest intervals:",stamps[0]-stamps[1],stamps[1]-stamps[2])
            print(f"{mode} n={count()} {end-t:.1f}s cpu={100*(cpu-c)/(end-t):.2f}% rss={median(mem)} pss={median(pss)} HWM={peak} KiB db={disk}B",flush=True)
            print(f"RSS first/last ten: {median(mem[:10])}/{median(mem[-10:])} KiB")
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
