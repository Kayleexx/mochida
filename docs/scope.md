# Why slow: high system CPU, small top process

At `80d380b` both readings matched their own Linux counters. They answer
different questions. Suggested labels: **System CPU (% of all logical CPUs)**
and **Top observed process (% of one logical CPU)**.
`diagnostics::explain` selects one positive, non-stale consumer from the
current sample, not a subtotal or a proven cause. PSI is a separate 10-second
wait measure.

```sh
cargo build --locked --release
python3 -B scripts/scope.py
taskset -c 0 python3 -B scripts/scope.py  # substitute an allowed CPU
```

Run on a quiet test machine: up to eight busy workers, private configuration,
no history. The script consumes headless JSONL in memory and prints aggregates
only. Linux 6.1.158+, 4 vCPUs, 100 ticks/s, no finite visible cgroup v2 quota.
Medians of three intervals for steady workers; one interval per burst.
All columns are percentages; **only Top uses one CPU as denominator**.

| Workers | Allowed CPUs | System | Direct stat | Top | Visible sum ÷ 4 | Direct workers |
|---|---:|---:|---:|---:|---:|---:|
| 1 | 4 | 25.56 | 25.75 | 99.97 | 25.49 | 25.00 |
| 8 | 4 | 100.00 | 100.00 | 51.11 | 100.21 | 99.24 |
| 4 between scans | 4 | 56.42 | 56.39 | 1.00 | 0.25 | 56.17 |
| 1 | 1 | 25.87 | 25.76 | 99.12 | 25.28 | 24.78 |
| 8 | 1 | 25.87 | 25.81 | 13.00 | 25.40 | 24.64 |
| 4 between scans | 1 | 17.49 | 17.65 | none | 0.00 | 15.73 |

Immediately after each line, compare [system CPU](system.md) with the
first eight aggregate `/proc/stat` deltas excluding idle and iowait from
busy, and [process CPU](telemetry.md) with start-verified user+system tick
deltas divided by tick rate and monotonic elapsed time. Intervals were
0.974–1.002 s, scans ≤5.92 ms. Maximum absolute errors: 0.19 and 1.26
percentage points respectively (5-point check). Reads are not atomic;
tick rounding and timing can put a normalized subtotal slightly above 100%.

The four 550 ms jobs started and were reaped between samples; their CPU
time came from the parent's waited-child counters. They contributed to
system CPU but had no process rows. Even persistent tasks can share the
load. Interrupts and steal also need not map to a process.

`taskset` constrained the test, not the kernel counters. A cpuset limits
placement; a CPU quota limits runtime, not the denominator. The script
reports affinity and the tightest readable `cpu.max` along the visible v2
hierarchy (`max` = no finite limit seen, `null` = unknown). A PID namespace
or access restrictions can hide processes even when `/proc/stat` covers
the host or guest kernel. These runs did not change namespaces or quotas;
the discrepancy alone cannot establish hidden load or throttling.
