"""Interleaved matched runs for release comparison.

Runs each binary in round-robin so slow drift in the guest affects every
binary, parses the `cpu=..% rss=.. pss=..` line that scripts/profile.py prints,
and reports median, minimum, maximum and spread per binary. One fast run is
never enough evidence; this harness refuses to summarise fewer than three.

  xvfb-run -a python3 scripts/matched.py --runs 5 --seconds 90 \
      --bin base=/tmp/base/mochida --bin head=target/release/mochida

Every run uses the same feature set, display size, population target and
interval because it delegates to scripts/profile.py unchanged.
"""
import argparse
import os
from pathlib import Path
import re
import statistics
import subprocess as sp
import sys

parser = argparse.ArgumentParser()
parser.add_argument("--bin", action="append", default=[], help="name=path")
parser.add_argument("--runs", type=int, default=5)
parser.add_argument("--seconds", type=int, default=90)
parser.add_argument("--mode", default="gui")
parser.add_argument("--target", type=int, default=300)
parser.add_argument("--watches", action="store_true")
parser.add_argument("--out", default="")
args = parser.parse_args()

if len(args.bin) < 2:
    parser.error("give at least two --bin name=path entries")
if args.runs < 3:
    parser.error("at least three matched runs are required for a distribution")
if not os.environ.get("DISPLAY"):
    parser.error("run under xvfb-run -a so every run has the same display")

bins = []
for entry in args.bin:
    name, _, path = entry.partition("=")
    if not Path(path).is_file():
        parser.error(f"missing binary {path}")
    bins.append((name, path))

pattern = re.compile(
    r"cpu=(?P<cpu>[\d.]+)% rss=(?P<rss>[\d.]+) pss=(?P<pss>[\d.]+) HWM=(?P<hwm>\d+) KiB"
)
measurements = {name: [] for name, _ in bins}
command = [
    sys.executable,
    "scripts/profile.py",
    "--seconds",
    str(args.seconds),
    "--target",
    str(args.target),
    "--mode",
    args.mode,
]
if args.watches:
    command.append("--watches")

for round_index in range(args.runs):
    for name, path in bins:
        run = sp.run(
            [*command, "--bin", path],
            capture_output=True,
            text=True,
            timeout=args.seconds * 6 + 300,
        )
        match = None
        for line in run.stdout.splitlines():
            found = pattern.search(line)
            if found:
                match = found.groupdict()
        if not match:
            print(f"{name} run {round_index + 1} produced no measurement", file=sys.stderr)
            print(run.stdout[-2000:], run.stderr[-2000:], file=sys.stderr)
            sys.exit(1)
        row = {key: float(value) for key, value in match.items()}
        row["round"] = round_index + 1
        measurements[name].append(row)
        print(
            f"{name:<12} run {round_index + 1} of {args.runs}: "
            f"cpu {row['cpu']:.2f}% rss {int(row['rss'])} KiB pss {int(row['pss'])} KiB",
            flush=True,
        )

lines = [
    "",
    f"matched {args.mode} runs: {args.runs} each, {args.seconds}s, "
    f"display {os.environ.get('DISPLAY')}, population target {args.target}",
    "",
    "| binary | cpu median | cpu min | cpu max | cpu spread | rss median | rss min | rss max | pss median |",
    "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
]
summary = {}
for name, _ in bins:
    rows = measurements[name]
    cpu = [row["cpu"] for row in rows]
    rss = [row["rss"] for row in rows]
    pss = [row["pss"] for row in rows]
    summary[name] = {
        "cpu": cpu,
        "cpu_median": statistics.median(cpu),
        "cpu_min": min(cpu),
        "cpu_max": max(cpu),
        "rss_median": statistics.median(rss),
        "pss_median": statistics.median(pss),
        "runs": rows,
    }
    lines.append(
        f"| {name} | {statistics.median(cpu):.2f}% | {min(cpu):.2f}% | {max(cpu):.2f}% | "
        f"{max(cpu) - min(cpu):.2f} pp | {int(statistics.median(rss))} | {int(min(rss))} | "
        f"{int(max(rss))} | {int(statistics.median(pss))} |"
    )
lines.append("")
names = [name for name, _ in bins]
for newer, older in zip(names[1:], names[:-1]):
    delta = summary[newer]["cpu_median"] - summary[older]["cpu_median"]
    lines.append(
        f"{newer} versus {older}: median {delta:+.2f} pp of one core "
        f"({'within' if abs(delta) <= 0.1 else 'outside'} the 0.10 pp noise band)"
    )
text = "\n".join(lines) + "\n"
print(text)
if args.out:
    Path(args.out).parent.mkdir(parents=True, exist_ok=True)
    Path(args.out).write_text(text)
    import json

    Path(args.out).with_suffix(".json").write_text(json.dumps(summary, indent=2) + "\n")
