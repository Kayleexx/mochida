"""Summarize MOCHIDA_FRAME_TIMING logs and optional native capture timestamps."""

import argparse
import json
import re
import subprocess
from bisect import bisect_right
from pathlib import Path
from statistics import median, quantiles


def percentiles(values):
    if not values:
        return None
    if len(values) == 1:
        return dict.fromkeys(("p50", "p95", "p99"), round(values[0], 3))
    cuts = quantiles(values, n=100, method="inclusive")
    return {f"p{p}": round(cuts[p - 1], 3) for p in (50, 95, 99)}


def frames(path, skip):
    rows = []
    scans = []
    for line in Path(path).read_text().splitlines():
        if line.startswith("frame us "):
            rows.append({k: int(v) for k, v in re.findall(r"(\w+)=(-?\d+)", line)})
        elif line.startswith("collector us "):
            scan = {k: int(v) for k, v in re.findall(r"(\w+)=(\d+)", line)}
            scans.append((scan["end"] - scan["work"], scan["end"]))
    if not rows:
        raise ValueError("no frame timing rows found")
    cutoff = rows[0]["t"] + skip * 1_000_000
    rows = [row for row in rows if row["t"] >= cutoff]
    scans.sort()
    starts = [start for start, _ in scans]
    overlap = []
    separate = []
    for row in rows:
        submitted = row["t"]
        pos = bisect_right(starts, submitted)
        during = pos > 0 and scans[pos - 1][1] > submitted - row["interval"]
        (overlap if during else separate).append(row["interval"] / 1000)
    return {
        "frames": len(rows),
        "interval_ms": percentiles([row["interval"] / 1000 for row in rows]),
        "work_ms": percentiles([row["work"] / 1000 for row in rows]),
        "simulation_ms": percentiles([row["sim"] / 1000 for row in rows]),
        "paint_ms": percentiles([row["draw"] / 1000 for row in rows]),
        "submit_ms": percentiles([row["submit"] / 1000 for row in rows]),
        "input_to_submit_ms": percentiles(
            [row["input"] / 1000 for row in rows if row["input"] >= 0]
        ),
        "scheduled_slots_missed": sum(row["missed"] for row in rows),
        "overlapping_collects": len(overlap),
        "interval_during_collect_ms": percentiles(overlap),
        "interval_outside_collect_ms": percentiles(separate),
    }


def capture(path, skip):
    output = subprocess.check_output(
        [
            "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
            "frame=best_effort_timestamp_time", "-of", "json", path,
        ],
        text=True,
    )
    points = [
        float(frame["best_effort_timestamp_time"])
        for frame in json.loads(output)["frames"]
        if "best_effort_timestamp_time" in frame
    ]
    points = [t for t in points if t >= points[0] + skip]
    intervals = [1000 * (b - a) for a, b in zip(points, points[1:])]
    return {
        "frames": len(points),
        "actual_rate": round(1000 / median(intervals), 2) if intervals else None,
        "mean_fps": round((len(points) - 1) / (points[-1] - points[0]), 2)
        if intervals and points[-1] != points[0]
        else None,
        "interval_ms": percentiles(intervals),
        "gaps_over_50_ms": sum(value > 50 for value in intervals),
        "largest_gap_ms": round(max(intervals), 3) if intervals else None,
        "nonincreasing_pts": sum(value <= 0 for value in intervals),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--log")
    parser.add_argument("--capture")
    parser.add_argument("--skip-seconds", type=float, default=5)
    args = parser.parse_args()
    if not (args.log or args.capture):
        parser.error("pass --log or --capture")
    result = {}
    if args.log:
        result["application"] = frames(args.log, args.skip_seconds)
    if args.capture:
        result["compositor_capture"] = capture(args.capture, args.skip_seconds)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
