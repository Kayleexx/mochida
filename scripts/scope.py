"""Compare Why slow's CPU inputs with aligned counters. Print aggregates only."""

import argparse
import contextlib
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from accuracy import HZ, require, start


def quota():
    root = Path("/sys/fs/cgroup")
    try:
        entry = next(
            s
            for s in Path("/proc/self/cgroup").read_text().splitlines()
            if s.startswith("0::")
        )
        group = root / entry[3:].lstrip("/")
        if (
            ".." in group.parts
            or str(os.getpid()) not in (group / "cgroup.procs").read_text().split()
        ):
            return None
        limits = []
        seen = False
        while group != root:
            try:
                value, period = (group / "cpu.max").read_text().split()
                seen = True
                if value != "max":
                    limits.append(int(value) / int(period))
            except FileNotFoundError:
                pass
            group = group.parent
        return min(limits, default="max" if seen else None)
    except (OSError, StopIteration, ValueError):
        return None


def burst(env):
    before = os.times()
    code = "import time\nend=time.monotonic()+0.55\nwhile time.monotonic()<end: pass"
    with contextlib.ExitStack() as stack:
        jobs = [
            stack.enter_context(subprocess.Popen([sys.executable, "-c", code], env=env))
            for _ in range(4)
        ]
        for job in jobs:
            require(job.wait() == 0, "burst failed")
    after = os.times()
    cpu = (
        after.children_user
        - before.children_user
        + after.children_system
        - before.children_system
    )
    return cpu, {job.pid for job in jobs}


def counters(children):
    data = Path("/proc/stat").read_bytes().splitlines()
    ticks = list(map(int, data[0].split()[1:9]))
    cpus = sum(line.startswith(b"cpu") for line in data) - 1
    refs = {}
    for pid in children:
        fields = Path(f"/proc/{pid}/stat").read_bytes().rsplit(b") ", 1)[1].split()
        refs[pid] = (int(fields[19]), int(fields[11]) + int(fields[12]))
    return time.monotonic(), ticks, cpus, refs


def compare(sample, before, after):
    now, ticks, cpus, refs = after
    elapsed = now - before[0]
    require(cpus == before[2] and cpus > 0, "CPU count changed")
    delta = [a - b for a, b in zip(ticks, before[1])]
    require(min(delta) >= 0 and sum(delta), "invalid system interval")
    busy = 100 * (sum(delta) - delta[3] - delta[4]) / sum(delta)
    system = sample["system"]["cpu"]
    require(system is not None, "missing system CPU")
    rows = {p["id"]["pid"]: p for p in sample["procs"] if not p["stale"]}
    values = [p["cpu"] for p in rows.values() if p["cpu"] is not None]
    errors = []
    private = 0
    for pid, (identity, total) in refs.items():
        row = rows.get(pid)
        old_start, old_ticks = before[3][pid]
        require(row and row["id"]["start"] == identity == old_start, "child identity")
        require(row["cpu"] is not None, "missing child CPU")
        expected = 100 * (total - old_ticks) / HZ / elapsed
        private += expected
        errors.append(abs(row["cpu"] - expected))
    return {
        "seconds": elapsed,
        "scan_ms": sample["latency_us"] / 1000,
        "cpus": cpus,
        "system": system,
        "stat": busy,
        "top_one_core": max((v for v in values if v > 0), default=None),
        "visible_all_cores": sum(values) / cpus if values else None,
        "private_ref_all_cores": private / cpus if refs else None,
        "max_child_error_pp": max(errors, default=None),
    }


def run(binary, env, count, intervals):
    with contextlib.ExitStack() as stack:
        children = [stack.enter_context(start("cpu1", env)).pid for _ in range(count)]
        cmd = [binary, "--headless", "--no-history", "--samples", str(intervals + 1)]
        with subprocess.Popen(
            cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env
        ) as monitor:
            raw = monitor.stdout.readline()
            previous = counters(children)
            require(
                raw and json.loads(raw)["system"]["cpu"] is None, "invalid first scan"
            )
            if not count:
                cpu, exited = burst(env)
                duration = time.monotonic() - previous[0]
            for raw in monitor.stdout:
                current = counters(children)
                sample = json.loads(raw)
                result = compare(sample, previous, current)
                if not count:
                    require(
                        duration < result["seconds"] - result["scan_ms"] / 1000
                        and exited.isdisjoint(p["id"]["pid"] for p in sample["procs"]),
                        "burst overlapped scan; retry on quieter machine",
                    )
                    result["private_ref_all_cores"] = (
                        100 * cpu / result["seconds"] / result["cpus"]
                    )
                yield result
                previous = current
            require(monitor.wait() == 0, "collector failed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", default="target/release/mochida")
    args = parser.parse_args()
    print(
        json.dumps(
            {
                "affinity_cpus": len(os.sched_getaffinity(0)),
                "visible_v2_quota_cores": quota(),
                "hz": HZ,
            }
        )
    )
    with tempfile.TemporaryDirectory() as root:
        env = dict(os.environ, XDG_CONFIG_HOME=root, XDG_DATA_HOME=root)
        for count, intervals in ((1, 3), (8, 3), (0, 1)):
            results = list(run(args.bin, env, count, intervals))
            require(len(results) == intervals, "incomplete run")
            for result in results:
                print(
                    json.dumps(
                        dict(
                            steady_children=count,
                            burst_children=0 if count else 4,
                            **result,
                        )
                    )
                )
                require(
                    abs(result["system"] - result["stat"]) <= 5, "system CPU mismatch"
                )
                if count:
                    require(result["max_child_error_pp"] <= 5, "process CPU mismatch")
