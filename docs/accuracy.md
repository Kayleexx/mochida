# Linux process accuracy check

Use an ordinary account on Linux with CPython 3 (OpenSSL enabled), procps `ps`,
readable procfs and disk-backed temporary space. No display or package install
is needed for the harness. It uses temporary XDG directories, `--headless`,
`--no-history`, and private child processes. It discards the JSONL stream after
comparison; it does not print names, IDs, paths or other rows.

```sh
cargo build --release --locked
python3 scripts/accuracy.py
# Optional: compare a previously built release, using the same harness.
python3 scripts/accuracy.py --bin /path/to/baseline/mochida --samples 8
```

The default runs eight scans at one-second cadence. Allow three busy CPU
threads, a 32 MiB touched allocation, Python worker overhead and seven 1 MiB
temporary writes. `--samples` accepts 4–60. A separate child appears after
the first scan, exits on stdin EOF, stays unreaped through the next scan
(`waitid` with `WNOWAIT`), then disappears after `wait`. This checks actual
sleep, zombie and disappearance observations, not a claim to catch all exits.

## What the numbers mean

The harness also intersects readable `(PID, start tick)` pairs before and
after the run and compares that set with non-stale rows in each scan. It
reports discrepancies rather than assuming the OS gives an atomic snapshot.
For the new system fields, values come from independent reads immediately
after each JSON line: `/proc/stat` aggregate deltas, `/proc/meminfo`,
`/proc/diskstats` whole-device sectors and `/proc/net/dev` bytes. The last
two use the same device-backed scope as [the provider](system.md) but not
the same counter files. A few milliseconds of skew can move an entire
write burst to a neighboring sample. This is not a calibration of every
driver or proof that unseen processes do not exist.

### Recheck after the procfs optimization

After introducing path-only directory handles, fast bounded single-record
reads and longer negative caching for unchanged sleeping processes, the
eight-scan run saw all 97 identities readable at both endpoints on every
scan. Latency median/max was 3.645/5.031 ms. One and two busy threads
measured 98.97/99.08 and 199.18/199.72% respectively (monitor/reference).
Maximum process CPU discrepancy was 1.162 points, I/O 0.110%; RSS was
identical to stat/ps and differed from smaps by 152 KiB. System CPU
maximum error was 0.113 points; available memory 0.246 MiB. Maximum
absolute read/write differences were 3.530/1.077 KiB/s, receive/transmit
0.131/0.853 KiB/s. Disk, network and memory activity on the rest of the VM
is not controlled. The comparison below was made before optimization.

### Integrated comparison on the development VM

Eight scans per release, `CLK_TCK=100`, 4 KiB pages. Both binaries found
every identity in the readable intersection on each scan (102 baseline,
103 integrated). Median scan latency was 2.878 → 3.564 ms; maxima 9.239 →
4.856 ms. This is a controlled child workload, **not** the 300-task GUI
benchmark. The later label, multi-pack fallback and summary changes do
not affect the reference CPU or process I/O formulas.

| Measurement | Main `9b8409b` | Integrated |
| --- | ---: | ---: |
| One thread, median % of core (app / kernel) | 99.95 / 99.96 | 99.81 / 99.81 |
| Two threads, same convention | 199.13 / 199.35 | 199.63 / 199.15 |
| Maximum process CPU error, percentage points | 0.795 | 0.999 |
| Maximum storage rate error | 1.271% | 0.098% |
| Maximum RSS difference vs stat/ps | 0 KiB | 0 KiB |
| Maximum RSS difference vs smaps_rollup | 152 KiB | 152 KiB |

New system CPU differed by at most 0.113 percentage points and available
RAM by 0.246 MiB. Total RAM and configured swap matched. Maximum read/write
differences were 0 / 33.260 KiB/s, RX/TX 0.005 / 0.011 KiB/s. Little read
traffic occurred: this is weak evidence for busy disks. No live battery,
temperature, PSI or GPU readings were available. Recheck on target hardware.

### Process methodology

* For each completed JSON line, immediately read the five stable children's
  `/proc/PID/stat`, `comm` and `io` before running `ps`. Check boot ID, start
  ticks, short name, parent, real UID, thread count, sleeper states and age
  (±1 second). CPU and storage must be unknown on first observation.
* CPU reference: `100 × Δ(utime + stime) / CLK_TCK / Δmonotonic_seconds`,
  separately timed per process. One active thread can approach 100%, two
  can approach 200%; scheduler contention and quotas matter. This is **not**
  the all-core system percentage. `ps %cpu` is a lifetime average and would
  not validate a one-second interval.
* RSS reference: field 24 × runtime page size and `ps rss` × 1024. Require
  the memory child to exceed the sleeper by >24 MiB. Also report the absolute
  difference versus `smaps_rollup` RSS where available, without imposing a
  gate: stat and ps use approximate counters; page-table accounting can
  differ. Neither RSS value measures private ownership or proportional share.
* Disk reference: change in `read_bytes + write_bytes` over monotonic time.
  After each snapshot except the last, request one write and `fsync`, then
  spend at least three CPU ticks hashing to exercise a full probe rather than
  the idle shortcut. This checks kernel storage charges, **not** syscall bytes
  or hardware bandwidth. Filesystems without storage accounting (e.g. tmpfs)
  can fail this check; point `TMPDIR` at a private disk-backed directory.

Fail on metadata or lifecycle mismatch, missing expected rates, or maximum
absolute error over 5 CPU percentage points, 1,024 KiB RSS against stat/ps,
or 5% of the positive disk reference. These are smoke-test bounds, not kernel
guarantees. JSON delivery lags the per-PID read by scan/serialization time;
the two windows overlap but are not atomic. At 100 Hz one tick per second
already means one percentage point. `ps` and the independent Python parser
ultimately use the same kernel; this tests interpretation, not the kernel.

## Matched release runs

Ubuntu 24.04 x86-64 cloud VM, Linux 6.1.158+, four CPUs, 100 ticks/s,
4,096-byte pages, Rust 1.100.1, Python 3.12.3, procps-ng 4.0.4. Sequential
default-feature release builds of `9b8409b` and that same tree with only
the collector fixes below, **before** integrating the rest of the monitor
changes. Eight scans each: 40 RSS comparisons, 35 CPU intervals and seven
storage intervals. Both passed, including the child lifecycle check.

| Metric | `9b8409b` | Collector patch |
|---|---:|---:|
| One busy thread, median core % (monitor / reference) | 99.98 / 99.95 | 100.00 / 99.99 |
| Two busy threads, median core % (monitor / reference) | 199.94 / 199.91 | 199.53 / 199.58 |
| Sleeping and memory children, median core % | 0 / 0 | 0 / 0 |
| CPU absolute error, median / max, points | 0.005 / 1.112 | 0.004 / 1.318 |
| Storage absolute relative error, median / max, % | 0.131 / 0.235 | 0.099 / 0.174 |
| Max RSS difference from stat or ps, KiB | 0 | 0 |
| Max memory-child RSS difference from smaps, KiB | 156 | 156 |

These short runs do not establish a precision improvement. CPU normalization
was already correct; the edge cases below require separate tests. No live
PSI, DRM or NVIDIA driver measurements were available in this guest.

## Collector audit

* The live collector identifies itself via the proc mount's `self` link,
  not a potentially unrelated same-number PID in a nested namespace. If the
  link is unavailable there is no guessed mascot or self PSS. PID and parent
  numbers are local to that proc mount. Don't combine histories from different
  PID namespaces as if they were one. Boot/PID/start ticks do not distinguish
  a same-tick reuse or a same-name exec.
* Disk timing now starts at the I/O probe, not before stat and status.
  Stat-only scans preserve the previous real counter timestamp. On gaps
  the collector no longer infers loss or recovery of visibility from stale
  rows. Synthetic tests exercise these paths and PID reuse.
* PSI `some avg10` is stall time, not CPU utilization. Replacing PSI with a
  proxy (or vice versa) resets that indicator's smoothing and pending switch;
  an active source that disappears no longer sustains weather via the old
  score. A fixture checks that high PSI followed by low load clears.
* [DRM accounting](https://docs.kernel.org/gpu/drm-usage-stats.html) permits
  temporary counter regressions. Keep the high-water mark per engine so a
  30 → 20 → 25 → 33 ns sequence contributes only 3 new ns, not 13.
  This can undercount a true reset until the old peak is reached.
  NVML per-PID queries require a readable initial Linux PID namespace
  (`PID_NS_INIT_INO`, `0xeffffffc`); otherwise device readings can still be
  present but context lists are null. Cached contexts are pruned on absence,
  stale rows or start-tick change, even between polls. [GPU caveats](gpu.md)
  still apply; these are fixture checks, not driver measurements.
