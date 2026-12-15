# Reproducing the mochida build

## Scope and environment

The December 2026 brief started from an empty repository: turn actual Linux processes into an interactive, original pixel-art ecosystem. Deliver a lightweight read-only monitor, persistent offline collection, replay, journal, local packs, desktop and headless modes; measure rather than assume performance. [Report](report.md) tracks all 27 feature areas, including gaps.

Ubuntu 24.04.4 x86-64 cloud guest, Linux 6.1.158+, AMD EPYC (4 vCPU), 16 GiB VM class. Stable rustc 1.100.1, system SQLite 3.45.1, GCC 13.3. GUI + audio release defaults, muted, recording on, DRM probes enabled, NVML off. No `/dev/dri`, `/dev/snd` or `/proc/pressure`. Tested fallback health, not sustained real PSI. See [installation](../README.md); QA also needs Python 3, Xvfb, xauth, scrot, xdotool, Weston, wayland-utils, desktop-file-utils, cargo-audit 0.23.0 and optionally Valgrind 3.22, strace.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features --locked
cargo test --no-default-features --locked
cargo check --locked --no-default-features --features gui
cargo build --workspace --release --locked
cargo doc --workspace --no-deps
cargo audit
python3 scripts/licenses.py
cargo tree -d
cargo tree -e features
bash scripts/package.sh
xvfb-run -a -s '-screen 0 1440x900x24' python3 scripts/gui.py /tmp/shots
xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/wayland.py /tmp/shots
```

GUI tests send keys and clicks; **use an isolated display**. They exercise real processes in temporary XDG directories and capture real screens. They check shutdown and, on Wayland, protocol commits, not pixel-perfect golden images. Inspect captures manually. Don't publish unreviewed screenshots.

## Performance methodology

```sh
target/release/mochida benchmark
xvfb-run -a python3 scripts/profile.py --seconds 20
xvfb-run -a python3 scripts/profile.py --seconds 20 --mode rest
xvfb-run -a python3 scripts/profile.py --seconds 90 --mode gui
# Optional full day; NOT executed
xvfb-run -a python3 scripts/profile.py --seconds 86400 --mode gui
valgrind --tool=massif --massif-out-file=/tmp/mochida.heap target/release/mochida --headless --no-history --samples 2 >/dev/null
strace -c target/release/mochida --headless --no-history --samples 4 >/dev/null
```

`profile.py` adds up to 220 owned sleep children to bring the real process population near 300. It waits three seconds before measuring and reads process-wide user+system ticks against elapsed monotonic time, median RSS/PSS from smaps_rollup and kernel VmHWM (a separate approximate counter). Burst adds 12 half-second children every second. Browser, server and compiler activity outside the test varies. The app launches no helper processes. Harness, test children and display server are excluded. Software rendering, Xvfb 21.1.12, 1280×720 except 288×148 pocket. One-second scans, three in eco, five in rest. H tests the pause path, not compositor detection.

### Release comparison

20 seconds per mode. Baseline is the initial integration binary **before** the history covering index, final art and tiering; it used the history source prior to the final transfer in 7aa47a6. Optimized measurement at 104c2b3; later changes added optional NVML, descendant inspection and UI fixes. Both use the same commands and default features. Live counts 299–303; not a controlled physical-hardware benchmark.

| Mode | CPU % of one core before → after | median RSS KiB before → after | after PSS / HWM KiB | archive bytes after |
|---|---:|---:|---:|---:|
| Headless | 2.30 → 0.95 | 7468 → 7840 | 5435 / 7812 | 155648 |
| World | 3.30 → 1.90 | 18952 → 19072 | 14361 / 19200 | 159744 |
| Eco | 1.35 → 1.30 | 18448 → 18592 | 14000 / 18392 | 94208 |
| Pocket | 2.45 → 1.60 | 14576 → 14630 | 11763 / 14908 | 163840 |
| Burst | 3.05 → 1.86 | 19096 → 19250 | 14419 / 19180 | 192512 |
| H rest | not measured → 0.50 | — → 18632 | 14014 / 18448 | 102400 |

**90.1 s bounded GUI soak** on the NVML-capable source with default features: 307 processes at end, 1.83% CPU, 19976 KiB RSS, 14237 KiB PSS, 20352 KiB HWM, 483328 B archive. Four 100-frame reports: p50 663–809 µs, p95 877–1119 µs, queue and lost samples zero at report times. CPU guard active at 4 FPS, **not** 30 FPS. Ceiling is 30 under activity, normally 7, eco 6. No assertion of sustained 30 FPS at 2%. Warm first present 28.7 ms during soak, 23.6–93.9 ms across optimized short windowed runs (from GUI entry, excludes process launch, not first complete telemetry). Release binary 4,106,336 bytes including essential art, GUI-free build 1,373,816 bytes measured earlier.

The original four-sample syscall profile attributed 89% of traced time to read/openat/close, with 2,433 getpid calls. Avoiding multi-file reads for unchanged sleepers was more valuable than rewriting the painter. Preserve disk timestamps across skipped polls; don't display zero for missing deltas. Massif's sampled heap peak was 599,614 bytes in the initial two-scan, no-history headless test, not RSS. Software sprite drawing and expansion were below 0.2 ms median; full-buffer presents remain a cost, but no GPU was available for a fair hardware comparison. Damage tracking is deferred, not assumed to help.

### Microbenchmarks

`benchmark` performs 10k stat parses, 30 live scans and deterministic balanced synthetic process trees. Live n=304: parse p50/p95 0.60/0.62 µs, full scan including identity/lifecycle 3.22/8.07 ms (tight loop, not one-second pacing). Synthetic p50/p95 in **microseconds**; update includes grouping, simulation returns visible actors, painting includes sprites and 2× expansion but not presentation. Store reads/writes are 20 iterations each in a scratch SQLite archive; short tails are illustrative.

| n | group/update | tree | simulation | paint | write | read |
|---:|---:|---:|---:|---:|---:|---:|
|100|19/30|6/7|1.9/2.2|151/181|1358/3265|157/236|
|300|35/45|19/27|1.9/2.2|168/346|3025/3932|357/455|
|1000|86/120|54/78|2.6/2.9|153/177|2946/4713|599/698|
|10000|448/509|325/359|3.7/3.9|171/194|11877/26380|6254/7134|

The 10k test is **not** 10k simultaneous host processes. No 24-hour run, battery/energy test, GPU measurement or warm-start distribution across machines was performed.
