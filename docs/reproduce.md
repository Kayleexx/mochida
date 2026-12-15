# Reproducing the mochida build

## Everyday Linux monitor

Start from the merged `9b8409b`, not a previous report. Use separate
release binaries, the same VM class, feature set and a quiet session. Keep
the name `mochida` for both GUI executables. All GUI commands below launch
their own X server; do not run the input scripts on your personal display.

```sh
git worktree add --detach /tmp/mochida-main 9b8409b
(cd /tmp/mochida-main && cargo build --release --locked)
base=/tmp/mochida-main/target/release/mochida
cargo build --workspace --release --locked
python3 scripts/compatibility.py "$base"
for binary in "$base" target/release/mochida; do
  python3 scripts/accuracy.py --bin "$binary"
  "$binary" benchmark
  for pair in 'gui 90' 'headless 25' 'rest 40' 'burst 20'; do
    set -- $pair
    xvfb-run -a python3 scripts/profile.py --bin "$binary" --mode "$1" --seconds "$2"
  done
  xvfb-run -a uv run --no-project --with python-xlib==0.33 scripts/latency.py --bin "$binary" --check
done
cargo test --release --locked --lib -- --ignored --nocapture --test-threads=1
xvfb-run -a python3 scripts/profile.py --mode gui --seconds 180 --watches
xvfb-run -a python3 scripts/pocket.py --seconds 25 --shot /tmp/pocket.png
xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/pocket.py --wayland
xvfb-run -a -s '-screen 0 1440x900x24' python3 scripts/gui.py /tmp/shots
xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/wayland.py /tmp/shots
xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/walkthrough.py /tmp/everyday.mp4
```

`--watches` adds up to 16 exact private sleeper identities and enables
pressure watches without desktop messages. It leaves history, the CPU/RAM
strip and guard enabled. For **24 hours** use the same isolated profile
command with `--seconds 86400 --watches` and redirect both streams to a
log. Allow for temporary database files, a growing log and the harness's
own result vectors. Check first vs last RSS, peak, lost writes, queue
depth, first present and frame batches. Run twice for variance. This is a
procedure, not a completed day-long soak.

`benchmark` uses deterministic process rows and a temporary archive in
the XDG cache. The summary query covers retained checkpoints in that same
benchmark, including earlier sizes, and reports five timings. Its p95 is
the maximum, not a tail estimate for production archives. See [accuracy
methodology](accuracy.md), [what counts](residents.md), [storage
semantics](history.md) and the [integrated report](report.md).

For the syscall investigation, start about 200 private sleeping children
and compare `strace -c -e openat,read,readlinkat,newfstatat,close,statx`
around each binary with `--headless --no-history --samples 5`, discarding
stdout and using private XDG directories. Terminate and wait for only those
children. Tracing changes syscall cost and can move a full disk probe across
the four-second boundary. Use the counts to locate extra work, never to
estimate untraced CPU percentages. Before the final optimization the two
runs made 9,449 and 16,034 calls in these classes, including 625 extra
`readlinkat` calls. The first single-record stat optimization by itself
did not fix the CPU regression (2.06% then 2.08% GUI).

The final version uses `O_PATH` for the process directory, handles short
stat and I/O records without a redundant EOF read, and staggers the
negative identity refresh for unchanged idle non-helpers. It still reads
each visible stat, keeps the same disk probe policy and does not reduce
the user's configured sampling frequency. The tradeoff is [documented
identity lag](identity.md). `--watches` is separate from the main pair,
not a concurrent stressor. The thread breakdown in `profile.py` reads
per-thread counters independently; rounding to kernel ticks and start/end
skew mean it need not sum to process CPU.

## Village refinement measurements

The older measurements below are the initial implementation record. For the
refinement pass, first build `24694b8` in a separate checkout and keep its
release binary **named `mochida`**. Use the same Ubuntu VM class and the
same process harness as below. Use its original `scripts/gui.py` for the
before screenshots (Details was not a separate view). After building the
new checkout, repeat on an isolated display:

```sh
cargo build --release --locked
xvfb-run -a python3 scripts/profile.py --mode gui --seconds 90
xvfb-run -a python3 scripts/profile.py --mode headless --seconds 25
xvfb-run -a python3 scripts/profile.py --mode rest --seconds 40
xvfb-run -a uv run --no-project --with python-xlib==0.33 scripts/latency.py --check
xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/walkthrough.py /tmp/mochida.mp4
```

Pass `--bin /path/to/before/mochida` to profile and latency scripts for
the baseline; omit `--check` when timing the old slower scheduler. Video
needs FFmpeg with x11grab and libx264. The recording's 20 fps is a capture
rate, **not** the application's frame rate.

* Input under a configured 4 FPS ambient ceiling, 40 key events after 50 ms
  waits: median/p95 XDamage response **200.09/200.66 → 2.03/2.38 ms**.
  This measures the window update on Xvfb, not input-to-photon latency.
  [Scheduling and separate component tests](render.md). Input can bring a
  frame forward without permanently raising ambient FPS. The guard remains
  enabled. No evidence for sustained 30 FPS under 2% CPU.
* Baseline 90.1 s, n=300: 1.95% CPU, 19,926 KiB median RSS,
  15,353 KiB PSS, 20,124 KiB HWM, 450,560 bytes disk. Four batches of
  100 frames had p50s 806–848 µs and p95s 952–1147 µs. All reported
  4 FPS, zero queue depth and no drops at reporting time.
* Final release (`a77595e`) 90.1 s, n=297: **1.73% CPU, 20,186 KiB
  median RSS (19.71 MiB)**, 15,220 KiB PSS, 20,080 KiB VmHWM,
  466,944 bytes archive. First present 30.25 ms. Four 100-frame
  groups reported 4 FPS, p50 771–837 µs, p95 880–1168 µs, queue 0 and
  no drops. Against the matched baseline, CPU decreased 0.22 points,
  median RSS grew 260 KiB, the archive grew 16 KiB and the highest
  batch p95 increased by 21 µs. VmHWM uses approximate kernel counters
  and need not equal the maximum smaps RSS.
* Integrated run before final text and aggregation repairs, 90.1 s,
  n=311: 1.69%, 20,730 KiB RSS, 15,289 KiB PSS, 21,020 KiB HWM,
  545,376 bytes disk. Three 100-frame p50s were 688–782 µs; p95s
  932–1009 µs. Real process populations vary; these aren't energy claims.
* Headless 25 s, n=294: 1.28% CPU, 7,968 KiB RSS, 4,995 KiB PSS.
  This fits 10 MiB but used more CPU than the original 0.95% short run.
  Rest 40 s, n=296: 0.40%, 19,344 KiB RSS. An earlier uncontrolled
  attempt recorded 1.88% and continued animation, so it was not evidence
  of rest. The revised probe separately focuses the window and sends H,
  then checks the last two stored intervals; both were five seconds.
* 10k synthetic grouping p50 rose from 482 to 1056 µs, storage from
  12.1 to 18.0 ms. Following and variant tracking add work. These run at
  sample cadence, not per animation frame. At 300 synthetic identities
  grouping was 32→36 µs and storage 2.09→2.09 ms. Frame display now omits
  expensive group member copies; selection fetches the full list. The
  10k model isn't a test of 10k real Linux processes.
* One added direct Rust dependency (`jiff` with system zoneinfo). Release
  executable 4,441,504 vs 4,106,336 bytes. No runtime network requirement,
  host tuning, extra telemetry daemon or GPU backend. See [CI caching](ci.md).
  No 24-hour run or physical-hardware benchmark.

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
bash scripts/install.sh --destdir /tmp/stage --no-build
bash scripts/install.sh --destdir /tmp/stage --uninstall
python3 scripts/accuracy.py
python3 scripts/scope.py
xvfb-run -a -s '-screen 0 1440x900x24' python3 scripts/gui.py /tmp/shots
xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/wayland.py /tmp/shots
```

`scripts/qualify.py` is the machine-local hardware pass: it compares mochida
against independent kernel interfaces (`/proc`, `sysfs`, `/proc/pressure`,
`diskstats`, `smaps_rollup`) and against optional reference tools when they are
installed, then writes a sanitised `qualification.json`/`qualification.md`.
Groups with no local capability report `skipped`, never a pass. It requires no
root and changes nothing on the host; `--notify` sends exactly one test
notification and `--gpu-workload` runs one bounded child.

`scripts/matrix.py` runs the twelve qualification scenarios (idle, autonomous
movement, interaction, treats, bell, night, churn, pocket, reduced motion, low
power, rest, headless) and prints CPU, RSS, PSS, frame percentiles, the
presented rate and measured input latency for each:

    xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/matrix.py /tmp/matrix

`scripts/village.py` drives the cosmetic layer under Xvfb (care panel, petting,
a treat, the ball, the bell, night) and records an 18-second clip, so village
claims are backed by the real application rather than by mockups.

`scripts/soak.py` is the bounded long-run pass with fixed ladders
(`smoke` 15 min, `stability` 1 h, `long` 6 h, `release` 24 h). It records RSS,
PSS, CPU, threads, frames, recorded breaks, database and WAL size and process
population every five seconds into `soak.csv`, then writes `summary.md`. It
churns only its own sleepers, navigates replay and pockets through keys, and
inserts synthetic ordinal-only frames into its own isolated archive to prove
conservative replay. It fails when resident memory grows after warmup, when the
process exits early or when shutdown hangs.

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
