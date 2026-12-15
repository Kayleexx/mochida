"""Interleaved replay/store benchmark comparison.

Runs `mochida benchmark` (see src/bench.rs) for each binary in round-robin,
extracts the 10,000-process section, and reports median/min/max for replay,
store, summary and tree. Interleaving keeps thermal and scheduler drift shared
across binaries.
"""
import argparse
from pathlib import Path
import re
import statistics
import subprocess as sp
import sys

parser = argparse.ArgumentParser()
parser.add_argument("--bin", action="append", default=[])
parser.add_argument("--runs", type=int, default=5)
parser.add_argument("--size", default="10000")
parser.add_argument("--out", default="")
args = parser.parse_args()
if len(args.bin) < 2 or args.runs < 3:
    parser.error("give at least two --bin name=path entries and three runs")

bins = []
for entry in args.bin:
    name, _, path = entry.partition("=")
    if not Path(path).is_file():
        parser.error(f"missing binary {path}")
    bins.append((name, path))

wanted = {"replay", "store", "summary", "tree", "group + update"}
line = re.compile(r"^(?P<name>[a-z +]+?)\s+p50\s+(?P<p50>\d+) ns\s+p95\s+(?P<p95>\d+) ns$")
section = re.compile(r"^Synthetic: (?P<n>\d+)$")
samples = {name: {} for name, _ in bins}

for round_index in range(args.runs):
    for name, path in bins:
        run = sp.run(
            [path, "benchmark"], capture_output=True, text=True, timeout=1800, check=True
        )
        current = None
        for text in run.stdout.splitlines():
            found = section.match(text.strip())
            if found:
                current = found.group("n")
                continue
            if current == args.size:
                row = line.match(text.strip())
                if row and row.group("name") in wanted:
                    key = row.group("name")
                    samples[name].setdefault(key, []).append(int(row.group("p50")))
        print(f"{name} run {round_index + 1} of {args.runs} done", flush=True)

lines = ["", f"10,000-process synthetic section, {args.runs} interleaved runs", ""]
header = "| metric | " + " | ".join(name for name, _ in bins) + " |"
lines += [header, "| --- | " + " | ".join("---:" for _ in bins) + " |"]
for key in ["group + update", "tree", "store", "replay", "summary"]:
    row = [f"| {key} "]
    for name, _ in bins:
        values = samples[name].get(key, [])
        if not values:
            row.append("| — ")
            continue
        row.append(
            f"| {statistics.median(values) / 1e6:.3f} ms "
            f"(min {min(values) / 1e6:.3f}, max {max(values) / 1e6:.3f}) "
        )
    lines.append("".join(row) + "|")
text = "\n".join(lines) + "\n"
print(text)
if args.out:
    Path(args.out).write_text(text)
