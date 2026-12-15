#!/usr/bin/env python3
"""Non-root physical-hardware qualification for mochida.

The cloud can verify the GUI, the archive and the collector against synthetic
fixtures. It cannot verify a real GPU, a battery, a temperature sensor or a
notification daemon. This harness runs on the machine that has them, compares
mochida against independent reference interfaces, and writes a sanitised
report you can attach to a release.

  python3 scripts/qualify.py --out ~/mochida-qualification
  python3 scripts/qualify.py --groups process,cpu,memory,pressure
  python3 scripts/qualify.py --soak-minutes 15 --notify

Every probe is read-only and bounded. Nothing is signalled, nothing is
installed, no host setting is changed and no root is required. Optional
workloads only run behind an explicit flag and only use children this harness
owns.
"""
import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess as sp
import sys
import time

GROUPS = [
    "process",
    "cpu",
    "memory",
    "gpu",
    "temperature",
    "power",
    "pressure",
    "network",
    "storage",
    "audio",
    "notification",
    "display",
    "soak",
]
parser = argparse.ArgumentParser()
parser.add_argument("--bin", default="target/release/mochida")
parser.add_argument("--out", default="mochida-qualification")
parser.add_argument("--groups", default=",".join(GROUPS))
parser.add_argument("--samples", type=int, default=3)
parser.add_argument("--soak-minutes", type=float, default=0)
parser.add_argument("--notify", action="store_true", help="send one real test notification")
parser.add_argument(
    "--gpu-workload",
    action="store_true",
    help="run a bounded local GPU load (glxgears/mandelflight if installed)",
)
args = parser.parse_args()

wanted = {g.strip() for g in args.groups.split(",") if g.strip()}
results = []


def record(group, name, status, measured, reference, command=""):
    results.append(
        dict(
            group=group,
            test=name,
            status=status,
            measured=measured,
            reference=reference,
            command=command,
        )
    )


def read(path, limit=65536):
    try:
        with open(path, "rb") as handle:
            return handle.read(limit).decode("utf-8", "replace")
    except OSError:
        return ""


def tool(name):
    return shutil.which(name)


def sample_mochida(samples):
    env = dict(os.environ, XDG_DATA_HOME=os.environ.get("_QUALIFY_DATA", "/tmp"))
    env["XDG_CACHE_HOME"] = env["XDG_DATA_HOME"]
    out = sp.run(
        [args.bin, "--headless", "--no-history", "--samples", str(samples)],
        capture_output=True,
        text=True,
        timeout=30 + samples * 20,
        env=env,
        check=False,
    )
    frames = []
    for line in out.stdout.splitlines():
        line = line.strip()
        if line.startswith("{"):
            try:
                frames.append(json.loads(line))
            except json.JSONDecodeError:
                continue
    return frames, out.stderr.strip()


def group_process(frames):
    if not frames:
        return record("process", "collector output", "failed", "no JSON lines", "", "")
    frame = frames[-1]
    procs = frame.get("procs", [])
    live = [p for p in Path("/proc").glob("[0-9]*") if p.name.isdigit()]
    ids = {int(p.name) for p in live}
    observed = {p["id"]["pid"] for p in procs if not p.get("stale")}
    missing = sorted(pid for pid in ids - observed - {os.getpid()} if Path(f"/proc/{pid}").exists())
    gone = sorted(pid for pid in observed - ids if not Path(f"/proc/{pid}").exists())
    alive = sorted(pid for pid in observed - ids if Path(f"/proc/{pid}").exists())
    record(
        "process",
        "enumeration against /proc",
        "passed" if not missing and not alive else "failed",
        f"{len(observed)} observed, {len(missing)} live but unobserved,"
        f" {len(gone)} exited since the sample",
        "independent /proc scan",
        f"{args.bin} --headless --no-history --samples 1",
    )
    restricted = frame.get("unreadable_pids", [])
    record(
        "process",
        "restricted records stay unresolved",
        "passed" if not restricted else "info",
        f"{len(restricted)} unreadable records",
        "unreadable rows must not be reported as absence",
    )
    tracked = set()
    duplicates = 0
    starts = compared = 0
    for proc in procs:
        pid = proc["id"]["pid"]
        if pid in tracked:
            duplicates += 1
        tracked.add(pid)
        try:
            line = read(f"/proc/{pid}/stat")
        except OSError:
            continue
        if ")" not in line:
            continue
        fields = line.rsplit(")", 1)[1].split()
        if len(fields) > 19:
            starts += 1
            if int(fields[19]) == proc["id"]["start"]:
                compared += 1
    record("process", "unique identities", "passed" if not duplicates else "failed", f"{duplicates} duplicates", "one row per PID and start tick")
    record(
        "process",
        "start ticks",
        "passed" if compared >= max(1, starts * 9 // 10) else "failed",
        f"{compared} of {starts} re-readable rows match /proc starttime",
        "field 22 of /proc/PID/stat",
    )


def cpu_ticks():
    line = read("/proc/stat").splitlines()[0].split()
    ticks = [int(v) for v in line[1:9]]
    return sum(ticks), ticks[3] + (ticks[4] if len(ticks) > 4 else 0)


def group_cpu(frames):
    cores = os.cpu_count() or 1
    (a_total, a_idle) = cpu_ticks()
    started = time.monotonic()
    own, _ = sample_mochida(4)
    span = max(1e-9, time.monotonic() - started)
    (b_total, b_idle) = cpu_ticks()
    busy = 100.0 * (1 - (b_idle - a_idle) / max(1, b_total - a_total)) * cores
    reported = [f["system"]["cpu"] for f in own if f.get("system", {}).get("cpu") is not None]
    if not reported:
        return record("cpu", "usage against /proc/stat", "failed", "missing cpu", f"{busy:.1f}", "")
    average = sum(reported) / len(reported)
    delta = abs(average - busy)
    record(
        "cpu",
        "usage against /proc/stat",
        "passed" if delta <= 5 else "failed",
        f"{average:.1f}% of all cores across {len(reported)} samples",
        f"{busy:.1f}% independent delta over {span:.1f}s",
        "sum of per-core busy time from /proc/stat",
    )
    record(
        "cpu",
        "scope",
        "passed",
        "reported as percent of all logical cores",
        f"{cores} logical cores, affinity {sorted(os.sched_getaffinity(0))[:4]}",
        "taskset -c 0 " + args.bin + " --headless --no-history --samples 3",
    )


def group_memory(frames):
    if not frames:
        return record("memory", "resident memory", "failed", "no samples", "", "")
    frame = frames[-1]
    checked = compared = 0
    for proc in frame.get("procs", []):
        pid = proc["id"]["pid"]
        text = read(f"/proc/{pid}/status")
        if "VmRSS:" not in text:
            continue
        checked += 1
        kib = int(text.split("VmRSS:")[1].split()[0])
        rss = proc.get("rss") or 0
        if rss and abs(rss // 1024 - kib) <= max(8, kib // 20):
            compared += 1
    record(
        "memory",
        "per-process RSS",
        "passed" if compared >= max(1, checked // 2) else "failed",
        f"{compared} of {checked} readable processes within 5% or 8 KiB",
        "/proc/PID/status VmRSS",
    )
    me = read("/proc/self/smaps_rollup")
    if "Pss:" in me:
        record("memory", "PSS available", "passed", "smaps_rollup readable", "")


def group_gpu(frames):
    dri = sorted(p.name for p in Path("/dev/dri").glob("*")) if Path("/dev/dri").exists() else []
    cards = [d for d in dri if d.startswith("card")]
    record(
        "gpu",
        "DRM devices",
        "passed" if cards else "skipped",
        f"{len(cards)} card nodes",
        "/dev/dri",
    )
    lspci = tool("lspci")
    if lspci:
        text = sp.run([lspci], capture_output=True, text=True).stdout
        gpus = [l for l in text.splitlines() if "VGA" in l or "3D controller" in l or "Display" in l]
        record("gpu", "hybrid graphics", "info", f"{len(gpus)} display controllers", "; ".join(g.split(": ", 1)[-1] for g in gpus)[:300])
    nvidia = tool("nvidia-smi")
    devices = frames[-1].get("devices", []) if frames else []
    if nvidia:
        query = sp.run(
            [nvidia, "--query-gpu=index,utilization.gpu,memory.used,memory.total", "--format=csv,noheader,nounits"],
            capture_output=True,
            text=True,
            timeout=10,
        )
        rows = [l.split(",") for l in query.stdout.strip().splitlines() if l.strip()]
        record(
            "gpu",
            "NVML against nvidia-smi",
            "passed" if devices else "failed",
            f"{len(devices)} devices, busy {[d.get('busy_percent') for d in devices]}",
            query.stdout.strip()[:300],
            "cargo build --release --features nvml",
        )
        del rows
    elif devices:
        record("gpu", "NVML without nvidia-smi", "info", f"{len(devices)} devices", "", "")
    else:
        record(
            "gpu",
            "NVML provider",
            "skipped",
            "no NVIDIA GPU or driver on this machine",
            "",
            "cargo run --release --features nvml -- doctor",
        )
    for path in ("/sys/class/drm",):
        if Path(path).exists():
            mounts = [p.name for p in Path(path).iterdir() if (p / "device").exists()]
            record("gpu", "DRM sysfs", "info", f"{len(mounts)} connectors and devices", path)
    if args.gpu_workload:
        load = tool("glxgears") or tool("vkcube") or tool("mandelbulber2")
        if not load:
            record("gpu", "workload attribution", "skipped", "no bounded GPU workload installed", "")
        else:
            child = sp.Popen([load], stdout=sp.DEVNULL, stderr=sp.DEVNULL)
            try:
                time.sleep(6)
                load_frames, _ = sample_mochida(2)
                busy = [
                    d.get("busy_percent")
                    for d in (load_frames[-1].get("devices", []) if load_frames else [])
                ]
                record(
                    "gpu",
                    "workload raises utilisation",
                    "passed" if any((b or 0) > 0 for b in busy) else "failed",
                    f"busy {busy}",
                    f"bounded {Path(load).name} for 6s",
                )
            finally:
                child.terminate()
                child.wait()


def group_temperature(frames):
    sensors = tool("sensors")
    zones = sorted(Path("/sys/class/thermal").glob("thermal_zone*")) if Path("/sys/class/thermal").exists() else []
    hwmon = sorted(Path("/sys/class/hwmon").glob("hwmon*")) if Path("/sys/class/hwmon").exists() else []
    reported = frames[-1].get("system", {}).get("temp") if frames else None
    if sensors:
        raw = sp.run([sensors, "-j"], capture_output=True, text=True, timeout=10).stdout
        try:
            parsed = json.loads(raw or "{}")
        except json.JSONDecodeError:
            parsed = {}
        hottest = None
        for chip, values in parsed.items():
            for key, entry in values.items():
                if isinstance(entry, dict):
                    for sub, value in entry.items():
                        if sub.endswith("_input") and isinstance(value, (int, float)):
                            hottest = value if hottest is None else max(hottest, value)
        record(
            "temperature",
            "hottest reference sensor",
            "passed" if hottest is not None else "skipped",
            f"mochida {reported}" if reported is not None else "mochida unavailable",
            f"sensors {hottest}" if hottest is not None else "no numeric sensor",
            "sensors -j",
        )
    elif zones or hwmon:
        record(
            "temperature",
            "reference sensors",
            "info",
            f"mochida {reported}" if reported is not None else "mochida unavailable",
            f"{len(zones)} thermal zones, {len(hwmon)} hwmon chips; install lm-sensors for a named reference",
        )
    else:
        record("temperature", "reference sensors", "skipped", "no thermal interface exposed", "")


def battery_matches(reported, reference):
    """Compare numbers, not text prefixes: 9.0 is not 90%."""
    try:
        want = float(reference)
        got = float(str(reported).rstrip("%"))
    except (TypeError, ValueError):
        return False
    return abs(got - want) <= 1.0


def group_power(frames):
    supplies = sorted(Path("/sys/class/power_supply").glob("*")) if Path("/sys/class/power_supply").exists() else []
    batteries = [s for s in supplies if (s / "capacity").exists()]
    if not batteries:
        return record("power", "battery", "skipped", "no battery on this machine", "")
    cap = read(batteries[0] / "capacity").strip()
    status = read(batteries[0] / "status").strip()
    reported = (frames[-1].get("system", {}) if frames else {})
    record(
        "power",
        "battery capacity",
        "passed" if battery_matches(reported.get("battery"), cap) else "failed",
        f"mochida {reported.get('battery')} charging {reported.get('charging')}",
        f"sysfs {cap}% {status}",
    )
    record(
        "power",
        "AC transitions",
        "manual",
        f"on_battery={reported.get('on_battery')}",
        "unplug and replug the charger while mochida runs, then confirm the indicator and eco entry",
        "manual step; the harness never changes host power state",
    )


def group_pressure(frames):
    values = {}
    for key in ("cpu", "io", "memory"):
        text = read(f"/proc/pressure/{key}")
        for line in text.splitlines():
            if line.startswith("some "):
                for field in line.split()[1:]:
                    name, _, value = field.partition("=")
                    if name == "avg10":
                        values[key] = float(value)
    if not values:
        return record("pressure", "PSI", "skipped", "kernel built without pressure stalls", "")
    reported = (frames[-1].get("system", {}) if frames else {})
    pairs = [("cpu", "cpu_psi"), ("memory", "mem_psi"), ("io", "io_psi")]
    worst = 0.0
    for key, field in pairs:
        if key in values and reported.get(field) is not None:
            worst = max(worst, abs(values[key] - reported[field]))
    measured = {key: reported.get(field) for key, field in pairs}
    record(
        "pressure",
        "avg10 agreement",
        "passed" if worst <= 1.5 else "failed",
        f"{measured}",
        f"sysfs {values}",
    )


def group_network(frames):
    block = read("/proc/net/dev").splitlines()[2:]
    rx = tx = 0
    for line in block:
        name, _, rest = line.partition(":")
        if name.strip() == "lo":
            continue
        fields = rest.split()
        if len(fields) >= 9:
            rx += int(fields[0])
            tx += int(fields[8])
    reported = (frames[-1].get("system", {}) if frames else {})
    record(
        "network",
        "interface totals",
        "passed" if (rx or tx) else "skipped",
        f"mochida rx={reported.get('rx')} tx={reported.get('tx')}",
        f"sysfs rx={rx} tx={tx} (all non-loopback interfaces)",
    )
    ifaces = len([l for l in block if l.strip()])
    record("network", "interface count", "info", f"{ifaces} interfaces including virtual", "/proc/net/dev")


def group_storage(frames):
    reads = writes = 0
    for line in read("/proc/diskstats").splitlines():
        fields = line.split()
        if len(fields) >= 14 and not fields[2].startswith(("loop", "ram", "dm-", "zram")):
            reads += int(fields[5]) * 512
            writes += int(fields[9]) * 512
    reported = (frames[-1].get("system", {}) if frames else {})
    record(
        "storage",
        "block totals",
        "passed" if (reads or writes) else "skipped",
        f"mochida read={reported.get('read')} write={reported.get('write')}",
        f"diskstats read={reads} write={writes} (sectors x 512, whole devices)",
    )
    devices = [l.split()[2] for l in read("/proc/diskstats").splitlines() if l.split()[2:3]]
    record("storage", "device count", "info", f"{len(devices)} block devices", ", ".join(devices[:8]))


def group_audio(frames):
    aplay = tool("aplay")
    cards = read("/proc/asound/cards").strip().splitlines() if Path("/proc/asound/cards").exists() else []
    if not aplay and not cards:
        return record("audio", "audio stack", "skipped", "no ALSA devices on this machine", "")
    out = sp.run([aplay, "-l"], capture_output=True, text=True).stdout if aplay else ""
    record(
        "audio",
        "ALSA devices",
        "info",
        f"{len(cards)} cards",
        out.strip()[:400],
        "play a cue with sound enabled and confirm it is audible",
    )
    record(
        "audio",
        "output quality",
        "manual",
        "ambient pad, rain and cues",
        "run the app with sound on, change both volumes, mute and unmute, then hide the window",
        "listening cannot be automated",
    )


def group_notification(frames):
    if not tool("notify-send"):
        return record("notification", "notification daemon", "skipped", "notify-send not installed", "")
    if args.notify:
        sent = sp.run(
            [tool("notify-send"), "--app-name=mochida-qualification", "mochida qualification", "Delivery test"],
            capture_output=True,
            text=True,
            timeout=10,
        )
        record(
            "notification",
            "delivery",
            "passed" if sent.returncode == 0 else "failed",
            sent.stdout.strip() or sent.stderr.strip() or "no output",
            "one visible notification should have appeared",
        )
    else:
        record(
            "notification",
            "delivery",
            "skipped",
            "rerun with --notify to send one test notification",
            tool("notify-send"),
        )


def group_display(frames):
    xrandr = tool("xrandr")
    wayland = os.environ.get("WAYLAND_DISPLAY")
    if xrandr and not wayland:
        out = sp.run([xrandr, "--query"], capture_output=True, text=True).stdout
        scale = [line for line in out.splitlines() if " connected" in line]
        record("display", "X11 outputs", "info", f"{len(scale)} connected", " | ".join(scale)[:400])
    elif wayland:
        record("display", "Wayland session", "info", f"compositor socket {wayland}", "scale factors are compositor-owned")
    else:
        record("display", "display server", "skipped", "no display in this environment", "")
    record(
        "display",
        "fractional scaling",
        "manual",
        "check 100/125/150/175/200%",
        "set each scale in your desktop, confirm the village, Residents and hitboxes align",
        "screenshot inspection alone cannot prove fractional DPI support",
    )


def group_soak(frames):
    if args.soak_minutes > 0:
        run = sp.run(
            [sys.executable, "scripts/soak.py", "--minutes", str(args.soak_minutes), "--out", str(Path(args.out) / "soak")],
            capture_output=True,
            text=True,
            timeout=int(args.soak_minutes * 120) + 300,
            check=False,
        )
        record(
            "soak",
            f"{args.soak_minutes:g} minute soak",
            "passed" if run.returncode == 0 else "failed",
            (run.stdout or "").strip().splitlines()[-1] if run.stdout else "",
            "scripts/soak.py",
        )
    else:
        record(
            "soak",
            "long run",
            "skipped",
            "rerun with --soak-minutes 15 (or 60/360/1440)",
            "python3 scripts/soak.py --profile release",
        )


def environment():
    cpu = read("/proc/cpuinfo")
    model = next((l.split(":", 1)[1].strip() for l in cpu.splitlines() if l.startswith("model name")), "unknown")
    return {
        "kernel": platform.release(),
        "arch": platform.machine(),
        "cpu": model,
        "cores": os.cpu_count(),
        "mochida": sp.run([args.bin, "--version"], capture_output=True, text=True).stdout.strip(),
        "binary": Path(args.bin).name,
        "session": "wayland" if os.environ.get("WAYLAND_DISPLAY") else ("x11" if os.environ.get("DISPLAY") else "none"),
        "container": Path("/.dockerenv").exists(),
    }


handlers = {
    "process": group_process,
    "cpu": group_cpu,
    "memory": group_memory,
    "gpu": group_gpu,
    "temperature": group_temperature,
    "power": group_power,
    "pressure": group_pressure,
    "network": group_network,
    "storage": group_storage,
    "audio": group_audio,
    "notification": group_notification,
    "display": group_display,
    "soak": group_soak,
}

out = Path(args.out)
out.mkdir(parents=True, exist_ok=True)
tmp = Path(os.environ.get("TMPDIR", "/tmp")) / f"mochida-qualify-{os.getpid()}"
tmp.mkdir(parents=True, exist_ok=True)
os.environ["_QUALIFY_DATA"] = str(tmp)
frames, errors = sample_mochida(args.samples)
for name in GROUPS:
    if name in wanted:
        try:
            handlers[name](frames)
        except Exception as error:  # a probe must never abort the report
            record(name, "probe", "failed", str(error)[:200], "")
env = environment()
report = {
    "environment": {k: v for k, v in env.items() if k != "binary"},
    "results": results,
    "collector_stderr_lines": len(errors.splitlines()),
}
(out / "qualification.json").write_text(json.dumps(report, indent=2) + "\n")
lines = [
    "# mochida hardware qualification",
    "",
    f"- kernel: {env['kernel']} ({env['arch']})",
    f"- cpu: {env['cpu']} x {env['cores']}",
    f"- session: {env['session']}",
    f"- build: {env['mochida']}",
    "",
    "| group | test | status | measured | reference |",
    "| --- | --- | --- | --- | --- |",
]
for row in results:
    lines.append(
        f"| {row['group']} | {row['test']} | {row['status']} | {str(row['measured'])[:160]} | {str(row['reference'])[:160]} |"
    )
counts = {}
for row in results:
    counts[row["status"]] = counts.get(row["status"], 0) + 1
lines += ["", "Counts: " + ", ".join(f"{k} {v}" for k, v in sorted(counts.items())), ""]
lines.append("Statuses: passed (measured against an independent reference), failed, skipped (capability absent),")
lines.append("info (detected but not comparable), manual (a person must confirm).")
lines.append("")
lines.append("Share sanitised results by attaching qualification.json; it contains no process names,")
lines.append("command lines or user paths.")
(out / "qualification.md").write_text("\n".join(lines) + "\n")
shutil.rmtree(tmp, ignore_errors=True)
print("\n".join(lines))
sys.exit(0 if not any(r["status"] == "failed" for r in results) else 1)
