#!/usr/bin/env python3
"""Compare live JSONL to procfs and procps for a private set of children."""

import argparse
import contextlib
import hashlib
import json
import os
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HZ = os.sysconf("SC_CLK_TCK")
PAGE = os.sysconf("SC_PAGE_SIZE")
MIB = 1024**2
JOBS = ("sleep", "cpu1", "cpu2", "memory", "disk")


def worker(job):
    stop = threading.Event()

    def busy():
        while not stop.is_set():
            hashlib.pbkdf2_hmac("sha256", b"test", b"fixture", 20000)

    threads = [
        threading.Thread(target=busy)
        for _ in range(int(job[-1]) if job.startswith("cpu") else 0)
    ]
    for thread in threads:
        thread.start()
    block = bytearray(b"x") * ((32 if job == "memory" else 1) * MIB)
    try:
        with tempfile.TemporaryFile() as out:
            print("ready", flush=True)
            for command in sys.stdin:
                if job == "disk" and command == "write\n":
                    out.write(block)
                    os.fsync(out.fileno())
                    # Advance CPU ticks to force a full probe even when blocked on stdin.
                    until = time.process_time() + 3 / HZ
                    while time.process_time() < until:
                        hashlib.sha256(block).digest()
                    print("done", flush=True)
    finally:
        stop.set()
        for thread in threads:
            thread.join()


def require(ok, detail):
    if not ok:
        raise RuntimeError(detail)


@contextlib.contextmanager
def start(job, env):
    with subprocess.Popen(
        [sys.executable, __file__, "--worker", job],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        env=env,
        text=True,
    ) as child:
        try:
            require(child.stdout.readline() == "ready\n", job + " failed to start")
            yield child
        finally:
            child.stdin.close()
            require(child.wait(timeout=5) == 0, job + " failed")


def reference(pid):
    base = Path("/proc") / str(pid)
    fields = (base / "stat").read_bytes().rsplit(b") ", 1)[1].split()
    at = time.monotonic()
    counters = dict(line.split(": ") for line in (base / "io").read_text().splitlines())
    return {
        "at": at,
        "name": (base / "comm").read_text().rstrip("\n"),
        "ticks": int(fields[11]) + int(fields[12]),
        "start": int(fields[19]),
        "rss": int(fields[21]) * PAGE,
        "disk": int(counters["read_bytes"]) + int(counters["write_bytes"]),
    }


def measure(sample, jobs, previous, errors, cpu):
    refs = {job: reference(child.pid) for job, child in jobs.items()}
    require(
        sample["boot"] == Path("/proc/sys/kernel/random/boot_id").read_text().strip(),
        "boot ID mismatch",
    )
    ids = ",".join(str(child.pid) for child in jobs.values())
    ps = subprocess.check_output(
        ["ps", "-p", ids, "-o", "pid=,ppid=,ruid=,nlwp=,rss=,etimes=,state="], text=True
    )
    rows = {
        int(pid): fields for pid, *fields in (line.split() for line in ps.splitlines())
    }
    procs = {p["id"]["pid"]: p for p in sample["procs"]}
    for job, child in jobs.items():
        row, ref = procs[child.pid], refs[job]
        parent, uid, threads, rss, age, state = rows[child.pid]
        require(
            not row["stale"]
            and row["id"]["start"] == ref["start"]
            and row["name"] == ref["name"],
            job + " identity",
        )
        require(
            (row["parent"], row["uid"], row["threads"])
            == tuple(map(int, (parent, uid, threads))),
            job + " metadata",
        )
        require(abs(row["age"] - int(age)) <= 1, job + " age")
        if job in ("sleep", "memory"):
            require(row["state"] == state == "S", job + " state")
        errors["rss_KiB"].append(
            max(abs(row["rss"] - r) for r in (ref["rss"], int(rss) * 1024)) / 1024
        )
        if not previous:
            require(row["cpu"] is None and row["io"] is None, job + " first rates")
            continue
        old = previous[job]
        dt = ref["at"] - old["at"]
        expected = 100 * (ref["ticks"] - old["ticks"]) / HZ / dt
        require(row["cpu"] is not None, job + " missing CPU")
        cpu[job].append((row["cpu"], expected))
        errors["cpu_pp"].append(abs(row["cpu"] - expected))
        if job == "disk":
            rate = (ref["disk"] - old["disk"]) / dt
            require(
                rate > 0 and row["io"] is not None,
                "no storage delta; use a disk-backed TMPDIR",
            )
            errors["io_pct"].append(100 * abs(row["io"] - rate) / rate)
    require(
        refs["memory"]["rss"] - refs["sleep"]["rss"] > 24 * MIB,
        "memory fixture not resident",
    )
    smaps = Path(f"/proc/{jobs['memory'].pid}/smaps_rollup")
    if os.access(smaps, os.R_OK):
        mapped = next(
            int(s.split()[1])
            for s in smaps.read_text().splitlines()
            if s.startswith("Rss:")
        )
        errors.setdefault("rss_vs_smaps_KiB", []).append(
            abs(procs[jobs["memory"].pid]["rss"] / 1024 - mapped)
        )
    return refs


def lifecycle(sample, probe, index):
    row = next((p for p in sample["procs"] if p["id"]["pid"] == probe.pid), None)
    if index == 1:
        require(row and row["state"] == "S" and row["cpu"] is None, "new sleeper")
        probe.stdin.close()
        os.waitid(os.P_PID, probe.pid, os.WEXITED | os.WNOWAIT)
    elif index == 2:
        require(row and row["state"] == "Z" and row["kind"] == 6, "unreaped child")
        probe.wait()
    elif index == 3:
        require(row is None, "reaped child still visible")


def visible():
    ids = set()
    for path in Path("/proc").glob("[0-9]*/stat"):
        try:
            start = int(path.read_bytes().rsplit(b") ", 1)[1].split()[19])
            ids.add((int(path.parent.name), start))
        except OSError:
            continue
    return ids


def system_reference(sample, old, errors):
    now = time.monotonic()
    ticks = list(map(int, Path("/proc/stat").read_text().splitlines()[0].split()[1:9]))
    mem = {line.split(":")[0]: int(line.split()[1]) * 1024
           for line in Path("/proc/meminfo").read_text().splitlines()}
    disks = {p.name for p in Path("/sys/block").iterdir() if (p / "device").exists()}
    links = {p.name for p in Path("/sys/class/net").iterdir() if (p / "device").exists()}
    counters = {}
    for line in Path("/proc/diskstats").read_text().splitlines():
        fields = line.split()
        if fields[2] in disks:
            counters[fields[2], "read"] = int(fields[5]) * 512
            counters[fields[2], "write"] = int(fields[9]) * 512
    for line in Path("/proc/net/dev").read_text().splitlines()[2:]:
        name, fields = line.split(":")
        if name.strip() in links:
            counters[name.strip(), "rx"] = int(fields.split()[0])
            counters[name.strip(), "tx"] = int(fields.split()[8])
    s = sample.get("system")
    if s:
        require(s["total"] == mem["MemTotal"], "total RAM")
        require(s["swap_total"] == mem["SwapTotal"], "swap capacity")
        errors.setdefault("available_MiB", []).append(abs(s["available"] - mem["MemAvailable"]) / MIB)
        if old:
            at, baseline, prior = old
            delta = [a - b for a, b in zip(ticks, baseline)]
            if s["cpu"] is not None and min(delta) >= 0 and sum(delta):
                busy = 100 * (1 - (delta[3] + delta[4]) / sum(delta))
                errors.setdefault("system_cpu_pp", []).append(abs(s["cpu"] - busy))
            if counters.keys() == prior.keys():
                for field in ("read", "write", "rx", "tx"):
                    if s[field] is not None:
                        total = sum(v - prior[k] for k, v in counters.items() if k[1] == field)
                        errors.setdefault(field + "_KiB_s", []).append(abs(s[field] - total / (now - at)) / 1024)
    return now, ticks, counters


def run(binary, samples):
    errors = {"rss_KiB": [], "cpu_pp": [], "io_pct": []}
    cpu = {job: [] for job in JOBS}
    previous = {}
    system = None
    scans = []
    before = visible()
    with tempfile.TemporaryDirectory() as root, contextlib.ExitStack() as stack:
        env = dict(os.environ, XDG_DATA_HOME=root, XDG_CONFIG_HOME=root, TMPDIR=root)
        jobs = {job: stack.enter_context(start(job, env)) for job in JOBS}
        cmd = [binary, "--headless", "--no-history", "--samples", str(samples)]
        with subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE) as monitor:
            for index, raw in enumerate(monitor.stdout):
                sample = json.loads(raw)
                system = system_reference(sample, system, errors)
                scans.append((sample["latency_us"], {(p["id"]["pid"], p["id"]["start"])
                                                      for p in sample["procs"] if not p["stale"]}))
                previous = measure(sample, jobs, previous, errors, cpu)
                if index == 0:
                    probe = stack.enter_context(start("sleep", env))
                elif index <= 3:
                    lifecycle(sample, probe, index)
                if index + 1 < samples:
                    disk = jobs["disk"]
                    disk.stdin.write("write\n")
                    disk.stdin.flush()
                    require(disk.stdout.readline() == "done\n", "write failed")
            require(
                monitor.wait() == 0 and len(cpu["sleep"]) == samples - 1,
                "incomplete stream",
            )
    stable = before & visible()
    missing = [len(stable - ids) for _, ids in scans]
    print(f"Readable before and after: {len(stable)}, missing by scan: {missing}")
    print(f"Scan us median={statistics.median(t for t, _ in scans)} max={max(t for t, _ in scans)}")
    print(
        f"n={samples}, CLK_TCK={HZ}, page={PAGE}; median CPU % core (monitor/reference)"
    )
    for job, pairs in cpu.items():
        print(job, "/".join(f"{statistics.median(v):.2f}" for v in zip(*pairs)))
        if job.startswith("cpu"):
            require(sum(v for _, v in pairs) > 0, job + " not active")
    for key, values in errors.items():
        print(
            f"{key} absolute error median={statistics.median(values):.3f} max={max(values):.3f}"
        )
    for key, limit in (("rss_KiB", 1024), ("cpu_pp", 5), ("io_pct", 5)):
        require(max(errors[key]) <= limit, f"{key} exceeds {limit}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", default="target/release/mochida")
    parser.add_argument(
        "--samples", type=int, choices=range(4, 61), default=8, metavar="4..60"
    )
    parser.add_argument("--worker", choices=JOBS, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.worker:
        worker(args.worker)
    else:
        run(args.bin, args.samples)
