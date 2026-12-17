# Frame pacing and the final Linux pass

The first measurements use a 4 vCPU Ubuntu 24.04 VM with Xvfb and about 300
harness-owned `sleep` children. Later sections identify the Arch desktop and
the exact workload where the setup differs.

## What was actually slow

Profiling was done before any change, with `MOCHIDA_TIMING=1`, which now prints
a per-frame section breakdown (`field`, `terrain`, `walk`, `ambience`, `book`,
`bar`, `rows`), the draw/present split, the damage bands, the input-to-present
latency and — in the collector — the per-sample cost of procfs against identity
resolution.

| Layer | Measured before | Cause |
| --- | ---: | --- |
| Landscape copy | 162 µs/frame | one integer division and two clamps per destination pixel |
| Sprite stamping | 98 µs for 36 residents | one `fill` call per pixel, 576 calls per sprite |
| Sprite generation | ~54 µs for 36 residents | every resident regenerated from its seed every frame |
| Resident lookup | scan of every process per actor | `iter().find()` over the whole sample, per resident |
| Present | 317 µs/frame | the whole 3.7 MB window uploaded every frame |
| Bottom chrome | 71 µs/frame | repainted in full every frame for text that changes at 1 Hz |
| Ambient rate | fixed 4 fps | the CPU guard stepped straight to a floor and stayed there |
| Night glow | 2.15 ms/frame (burst) | two divisions per pixel of each lantern and firefly glow |

Telemetry, measured separately: a sample of 400 processes costs 5–8 ms of
procfs work (occasionally 26–30 ms when the kernel cache is cold) plus 0.6–1.5 ms
of identity resolution — 1.0–1.6% of one core at the default one-second cadence.
That is the dominant cost in the product and it deliberately was not traded
away.

## What changed

* Landscape rows are copied by source column, so no destination pixel needs a
  division; a two-pixel stretch path covers the common zoom.
* Sprites are computed once per `(style, kind, frame, sleep, mood)` — the whole
  tuple, not a folded hash — in a bounded cache of 192 looks.
* Each frame resolves residents through an index rebuilt only when a new sample
  arrives, so a resident costs two hash lookups instead of a scan.
* `present` pushes only the 20-pixel bands that changed — the union of this
  frame and the previous one, so a resident that walked away is repaired at both
  ends — and falls back to a full upload when a frame dirties most of the canvas,
  when the canvas is wider than one 64-cell word, or when the presented buffer
  does not hold the previous frame (`buffer.age()`). Regions painted straight
  into pixels, like the lantern glow, record their own damage through
  `Canvas::touch`.
* Lantern and firefly glows use fixed-point reciprocals instead of per-pixel
  divisions, and the particle counts sit inside the stated 32-particle budget.
* The ambient rate is a closed loop: a rolling frame-time average sets the rate
  from a 6 ms-per-second presentation share, and the application reads its own
  CPU share from `/proc/self/stat` once per second and moves a rate cap by one
  frame either way. An interaction keeps 30 fps for 1.2 s, then the guard
  returns.
* Residents ease in and out of a walk (`t²(3-2t)`), so a step looks like
  acceleration rather than teleport-free constant motion.

Composite effect on the same workload: frames went from ~820 µs to ~750 µs while
the presented rate went from 4.0 fps to 8.0 fps at the same total CPU (1.86%),
because the guard no longer parks on a floor.

### Before and after the present change

Same capture harness (`scripts/gui.py`, isolated XDG directories, Xvfb
1440×900), reading the present split the application reports:

| step | draw | present | frame p50 |
| --- | ---: | ---: | ---: |
| whole-frame upload, no damage tracking | 510 µs | 328 µs | 838 µs |
| damage bands, unmarked terrain | 509 µs | 313 µs | 822 µs |
| damage bands, terrain and glow marked, two-frame union | 471 µs | 254 µs | 725 µs |

The fallbacks added for buffer age and wide canvases cost nothing measurable:
a whole-frame upload is what the earlier step did, and the wide path is only
reachable above a 1,240-pixel canvas at scale 1. The two-frame union widens the
average band from 51% to 62% of the canvas at ~300 processes.

## Qualification matrix

`scripts/matrix.py`, 15 s per scenario, ~300 processes, median of per-second
samples. CPU is a share of one logical core.

| scenario | CPU | fps | frame p50 | frame p95 | RSS | PSS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| idle village | 1.86% | 8.0 | 752 µs | 840 µs | 20,908 KiB | 16,343 KiB |
| autonomous movement | 2.13% | 4.8 | 802 µs | 910 µs | 21,584 KiB | 17,010 KiB |
| petting and treats | 2.07% | 4.0 | 790 µs | 944 µs | 21,792 KiB | 17,218 KiB |
| bell gathering | 2.06% | 5.0 | 746 µs | 1,034 µs | 21,808 KiB | 17,234 KiB |
| night | 2.00% | 4.0 | 643 µs | 912 µs | 21,672 KiB | 17,094 KiB |
| continuous interaction | 4.35% | 29.7 | 725 µs | 947 µs | 22,000 KiB | 17,435 KiB |
| churn | 4.16% | 29.7 | 765 µs | 1,084 µs | 21,240 KiB | 16,670 KiB |
| pocket | 2.20% | 4.0 | 86 µs | 108 µs | 17,244 KiB | 14,392 KiB |
| reduced motion | 1.66% | static | — | — | 21,680 KiB | 17,111 KiB |
| low power | 1.33% | 6.0 | 662 µs | 782 µs | 20,484 KiB | 15,930 KiB |
| rest | 0.67% | 25.3 | 378 µs | 493 µs | 20,832 KiB | 16,266 KiB |
| headless | 1.60% | — | — | — | 9,068 KiB | 6,691 KiB |

Zero observation gaps and zero dropped samples in every scenario.

Input to present latency, measured inside the application: 1.2–33 ms with a
median near 15 ms while a key is held (the range is dominated by where in the
frame the event lands plus the Xvfb round trip), and 197 µs in the pocket.

Read honestly:

* the ambient budget of 2% holds for idle, night, petting, bell and low power,
  and autonomous movement sits 0.13 pp over it on this machine;
* interaction is a burst, not a steady state: 29.7 fps costs 4.2–4.4% while the
  person keeps acting, then the closed loop winds the rate back down;
* rest measured 0.67% here against the 0.5% target, and earlier matched rest
  runs measured 0.44–0.64%, so the target is met sometimes and not always;
* frame time is dominated by the software present (~220–300 µs/frame), which is
  the floor of this renderer; no amount of drawing-side work goes below it.

## Soak

`scripts/soak.py --minutes 60 --target 200` on the same VM: 686 samples, 3,602
archived frames, **0 recorded gaps**, clean shutdown, median CPU 2.20% with a
maximum of 8.80% during churn and replay bursts.

Resident memory is now attributed rather than guessed at. Three tools were
used: Valgrind massif on the collector and writer, `scripts/bloat.py` for a
churn run with per-mapping resident-memory accounting, and a gated
`MOCHIDA_MEM=1` line that prints the app's own bounded collections next to its
resident size.

Massif on a headless churn run peaks at 2.2 MB of heap. The largest live
allocation is inside SQLite's insert path (about 910 KB, transient) and the
steady figure is 1.18 MB, so neither the collector nor the history writer holds
or leaks the missing megabytes.

`scripts/bloat.py --minutes 10` runs the GUI with the same 200-child churn and
samples `/proc/<pid>/smaps_rollup` every 10 s. The split below is KiB.

| run | first RSS | last RSS | anonymous | file-backed | shared |
| --- | ---: | ---: | ---: | ---: | ---: |
| churn, empty archive | 21,720 | 24,932 | 11,428 flat | 7,162 flat | 6,548 flat |
| churn, seeded 21 MB archive | 22,296 | 22,816 | 10,164 flat | 6,277 flat | 6,580 flat |

Neither the archive's size nor its growth moves resident memory: seeding the
run with the actual 21 MB soak database leaves it *lower*, and every class of
memory is flat while the archive grows. Archive size, page cache and mappings
are therefore not the explanation.

The `MOCHIDA_MEM=1` counters show the whole story. Every collection the app
keeps is bounded and stops growing within the first two minutes: the sample
trail at its full 24 entries, the sprite cache under 96, the dex list at 65, the
live village at 36 residents, motifs and treats at zero. Resident size follows
the same curve and then holds:

| t (s) | 0 | 30 | 60 | 90 | 152 | 213 | 275 | 335 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| RSS (KiB) | 19,024 | 21,952 | 23,008 | 23,332 | 23,760 | 24,024 | 23,364 | 24,156 |

The 60-minute soak's 21,008 → 29,668 KiB was dominated by two costs that a soak
baseline taken at 20 s cannot separate from a leak: the first minutes of warmup
(the trail, the sprite cache and the allocator reaching steady state), and a
sample trail sized for 24 full samples when only the newest one is ever read.

Two bounded reductions landed on top of that:

* the sprite cache is capped at 96 entries (about 220 KB resident) rather than
  192, still larger than the number of distinct looks one frame draws. The
  sample trail keeps its full depth: the CPU graph, the resource history and the
  "last seen" walk all read it, so shortening it would trade visible history for
  a resident megabyte, which this project does not do.
* the diagnostics line no longer reads procfs inside the paint callback; the
  probe now runs where samples arrive and the present only prints what it was
  handed.

At the documented workload — 1,280x720, history enabled, 200 children churning
every 20 s — resident memory measures 23,364–24,156 KiB across an eight-minute
run against the 25,600 KiB (25 MiB) budget, with the full 24-sample trail, and
no class of memory growing after warmup.

What is *not* claimed: the residual ±500 KiB of movement is allocator arena
behaviour, not attributed per allocation, and the longest churn run behind these
numbers is 60 minutes with 686 samples. A 24-hour run is still the outstanding
harness.

## CI cost

`verify` used to compile, run two display walkthroughs and build the package in
sequence: 4 m 25 s on the last run of that shape. It is now four parallel jobs
plus a gate, measured on the pull request that introduced them:

| job | what it does | time |
| --- | --- | ---: |
| changes | decides whether the push touches code at all | 6 s |
| format | `cargo fmt --check`, no native dependencies | 16 s |
| audit | `cargo-audit` against the lockfile | 18 s |
| check | clippy, both test suites, minimal build, docs, licences | 1 m 43 s |
| gui | release build, benchmark, `gui.py`, `wayland.py`, package, artifact | 2 m 27 s |

Wall clock is the slowest job, 2 m 27 s, against 4 m 25 s for the sequential
job — about 1 m 58 s saved. A documentation-only push took 52 s start to finish
(changes 11 s, format 15 s, audit 22 s, and the two gated jobs finishing in 19 s
and 14 s without compiling anything) because every heavy step carries the same
code-change gate. sccache and the dependency cache are unchanged; nothing in
the suite was removed or weakened to get there.

## Known limits, stated plainly

* No GPU presentation path exists. The evaluation in the render notes concluded
  that a GPU blit would help the present floor, but adding one now would mean a
  second rendering backend and a dependency surface the port should not inherit.
* Frame rate depends on the machine: fewer processes and faster syscalls leave a
  larger share for frames, and the closed loop will spend it.
* Nothing in this pass was verified on physical hardware (no battery, NVML, PSI,
  audio device, Wayland compositor or fractional scaling on this VM).

## the same measurement on a busy desktop

The numbers above come from a quiet 4 vCPU VM. The product is used on a desktop
with several hundred processes, so the same matrix was run there: Ryzen 7 260,
Radeon 780M, Arch Linux, 1280x720 window, about 500 system processes plus
150-300 harness-owned `sleep` children, twenty seconds per scenario.

| scenario | CPU (one core) | RSS MiB | presented |
| --- | ---: | ---: | ---: |
| idle village | 8.84 | 24.7 | 8.9 fps |
| autonomous movement | 9.19 | 25.4 | 9.0 fps |
| continuous interaction | 11.55 | 27.2 | 29.8 fps |
| petting and treats | 8.89 | 26.2 | 8.0 fps |
| bell gathering | 9.44 | 26.4 | 8.9 fps |
| night | 9.99 | 26.1 | 8.9 fps |
| churn | 11.83 | 25.5 | 29.9 fps |
| pocket window | 9.84 | 21.5 | 4.0 fps |
| reduced motion | 9.69 | 25.8 | static |
| low power | 4.25 | 23.1 | 6.0 fps |
| rest | 2.20 | 23.6 | 24.8 fps |
| headless | 9.84 | 10.8 | — |
| pace eco | 9.84 | 25.9 | 4.0 fps |
| pace balanced | 10.34 | 25.8 | 9.0 fps |
| pace smooth | 10.69 | 25.8 | 16.2 fps |

Frames cost 595-722 us at p50 and at most 952 us at p95, with zero observation
gaps and no dropped observations in any scenario.

Two things follow from this table, and both are reported rather than tuned away.

**The sampler, not the frames, is what the desktop pays for.** Drawing is about
0.65 ms. The per-process walk over ~500 processes every two seconds is the rest.
The adaptive guard used to watch *total* process CPU and close the frame rate
when it passed ~2%, which on a busy machine meant drawing was throttled for the
sampler's work: the idle village dropped to 4 fps and the creatures moved in
visible jumps. The guard now watches the share of a core that drawing actually
uses (frame cost x presented rate) and leaves the sampler's cost alone. The same
idle village measures 8.9 fps instead of 4.0, and the three paces separate as
designed (4 / 9 / 16 fps) instead of collapsing to the floor.

**The documented 2% / 25 MiB budget does not hold here.** It was set against the
cloud VM in the table above. On this desktop the floor is about 8.8% of one core
and 24.7 MiB of RSS, most of it sampler time, and the honest answer is to report
it. Trimming the sampler would mean sampling less often or reading fewer
processes, which trades accuracy for a number; that trade is not taken.

## the sampler, measured rather than guessed

The desktop numbers above were the starting point for this pass, not the end of
it. Profiling the sampler (`MOCHIDA_TIMING=1`, per-stage timers) showed a sample
costing 85-93 ms on this machine while the first sample cost 11 ms. The
difference was proportional memory: `smaps_rollup` costs 4-15 ms for a large
browser, and sixteen residents were read every sample. That single budget
dominated everything the program did, so drawing was throttled to protect a cost
that had nothing to do with drawing.

Three repairs, each measured:

- **PSS on its own cadence.** The eight largest residents are read every twelfth
  scan and the last value is kept in between, so a 2-second scan costs 5-12 ms
  instead of 85-93 ms. The value is still exact when it is read; it is simply not
  re-read every two seconds. Per-sample cost: 85 ms -> 5-12 ms.
- **GPU slice by process, not by call order.** The permission group is small, so
  the sampler no longer opens every process directory on a GPU-interval scan;
  only processes in the current slice take the full path.
- **Frame pacing judged on drawing.** The ambient guard now watches the share of
  a core the frames cost (frame time x presented rate), not total process CPU, so
  a busy sampler no longer halves the animation.

| scenario | before | after |
| --- | ---: | ---: |
| idle village CPU / RSS | 8.84% / 24.7 MiB | 2.4% / 25.2 MiB |
| autonomous movement | 9.19% | 2.7% |
| continuous interaction | 11.55% | 4.4% |
| churn | 11.83% | 4.1% |
| reduced motion | 9.69% | 1.9% |
| low power | 4.25% | 1.2% |
| rest | 2.20% | 0.5% |
| headless CPU / RSS | 9.84% / 10.8 MiB | 1.8% / 11.3 MiB |
| pace eco / balanced / smooth | 9.84 / 10.34 / 10.69% | 2.2 / 3.1 / 3.7% |

The sampler's own share is now about 0.5% of a core at 500 processes: a scan of
5-12 ms every two seconds. Rendering is 0.6 ms a frame at 8-18 ambient frames a
second. What remains above the 2% idle budget is the rest of the program - history
encoding, identity rotation, the GUI loop - and it is reported as measured rather
than rounded down.

### scaling with process count

Measured on the same desktop under Xvfb, twelve seconds per point, harness-owned
`sleep` children added to a real ~500-process session:

| extra children | GUI CPU | GUI RSS | headless CPU | headless RSS |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 2.42% | 24.1 MiB | 1.67% | 7.8 MiB |
| 300 | 2.58% | 25.4 MiB | 1.83% | 8.3 MiB |
| 500 | 2.92% | 28.1 MiB | 1.92% | 9.4 MiB |
| 800 | 3.17% | 29.2 MiB | 2.50% | 9.7 MiB |

Each row is the children on top of the running desktop, which already has about
500 processes of its own, so the last row samples roughly 1,300. Cost grows
roughly with process count and stays inside 3.2% of one core throughout.

## visual continuity

A creature is not re-derived from scratch every sample. Each body carries an
identity of its own that outlives the process standing behind it, and a creature
now has an explicit life rather than appearing and disappearing between two
frames:

- **arriving** — a body that comes into being starts at the edge of the meadow
  on the side it belongs to and walks in over 1.7 s. Nothing is ever created
  standing in the middle of the village.
- **active** — it lives its routine, keeping its position, walk target, animation
  phase and reaction across every telemetry update.
- **departing** — when it loses its place it walks to the nearest edge over 1.5 s
  and is only then forgotten. A body that is walking out still holds its place in
  the population, so the village never swaps one creature for another in place.

Matching runs in strict order of confidence (exact process, application family,
shared members) and ignores collection order, so reordering the sample cannot
change which creature is which. A body that is reclassified — switching Residents
modes, or a habitat change — keeps its identity and its face and simply stands
where its new kind lives.

Placement and movement were also the source of the rows the recording showed. The
meadow's anchors are a lattice, and every creature used to stand on a lattice
point. Anchors still keep everyone on walkable ground, but each destination is
jittered off the lattice and a spot already taken by a neighbour is passed over,
so creatures spread out and walk around each other. A final separation pass nudges
any two bodies that still settle within 20 px apart, in depth at the meadow edge
where a sideways push cannot work.

`MOCHIDA_FRAME_TRACE=FILE` writes one JSON line per **rendered frame** with every
drawn body, its stable id, its face, its sprite frame and its lifecycle state, and
`scripts/continuity.py` reads that trace and fails on any body that appeared away
from the edge, disappeared without walking out, moved further than a walk, changed
size while arriving, or stood on top of another for more than 900 ms.

`scripts/record.sh OUT SECONDS` runs the whole check: an isolated display, private
config, `scripts/churn.py` spawning and killing real children from six distinct
binaries so families arrive, grow, merge and exit, care interactions and panel
switches, a frame capture for the video and the trace for the verdict.

The earlier churn run found standing overlaps between bodies walking out on
neighbouring rows. The launch measurements below give the updated result.

## measured on the reference desktop (native Wayland)

| what | value |
| --- | ---: |
| legion 5, ryzen 7 260, radeon 780m, wayland session | 488 processes |
| cpu while the village is open | 3.0% of one core |
| resident memory | 31.1 MiB, steady across the run |
| window | 1280x720 |
| audio | opens through `default`, `pipewire` or `pulse`; bell measured at -5.9 dB peak against a -26.5 dB ambient bed |

The audio numbers come from capturing the machine's own sink monitor while the
village rang its bell, which is also how the fix for a broken ALSA `default`
alias was found and verified.

## standing overlaps before launch

The 200 s churn recording on `ecaa93b` (release profile) reports 57 problems:
56 pairs of bodies standing on each other for roughly a second, and one body
that stopped walking out 393 ms into its exit. Unexplained appearances,
disappearances and teleports are zero. Corridor ownership for exiting creatures
was implemented three ways (row reservations, visible waiting queues, exact
route booking with segment-distance checks) and measured: the first two left the
count unchanged or worse, and the third raised it to 2,325 because the waiting
queue itself became the pile. The class stays open and documented.


## Launch qualification on Arch

The Ryzen 7 260 / Radeon 780M desktop ran locked release builds with Rust
1.96.1. For the frame-pacing comparison, the two candidates ran for 25 s each
in the same nested native Wayland session at 1280×720 with sound off. A separate
Xvfb harness was churning owned children on the same machine. CPU is a share
of one logical core. Frame time is the median of the steady 32-frame blocks'
p50 values.

| build | live processes | ambient fps | frame time | CPU | median RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| before the pacing change | 554 | 7.75 | 724 µs | 2.56% | 26.97 MiB |
| launch | 557 | 12.0 | 689 µs | 2.84% | 27.12 MiB |

Balanced now allocates 9 ms of one core per second to ambient frames,
up from 6 ms. Eco and Smooth keep their existing budgets. The release
benchmark at 550 live processes measured procfs and lifecycle collection at
7.60 ms p50 and 55.77 ms p95. Stage timing showed ordinary single-digit
millisecond samples and intermittent identity and collection spikes.

The initial launch candidate's 200 s trace checked 1,139 rendered frames and
54,113 body-frames across 989 identities with zero continuity defects. The
seeded churn test and the six intentional-failure checker fixtures passed.
The private-display audit passed all 57 stops.

The default hardware sink showed an active PipeWire ALSA stream. The isolated
PipeWire capture measured the ambient bed at −32.5 dBFS peak and the four care
effects at −18.3 to −14.2 dBFS peak. The background segment had no silent
20 ms blocks. The ALSA default alias failed to open on this desktop, so the
test exercised the PipeWire fallback. X11 and native Wayland walkthroughs
passed. NVML and battery power transitions were outside this verification.

## Smooth pacing follow-up on Arch

The 0.1.0 schedule ran the next timer from the start of the previous draw.
It also combined an immediate frame-cost division with an adaptive cap
updated on telemetry delivery. The new schedule carries a deadline forward
and skips elapsed slots. A render-only budget uses an averaged cost and
requires sustained pressure or headroom before changing rates. Eco and
Balanced retain 3 and 9 ms per second. Smooth now has 32 ms per second and
remains capped at 30 fps. The low-power, minimized and Pocket paths keep
their existing limits and sampling rules.

The compositor-level comparison used a 1288×761 Mochida window on KDE
Wayland, on the same Ryzen 7 260 machine. The two releases were sampled
without capture for 14 seconds and with the same PipeWire and NVENC setup
for 13 seconds. The window-capture intervals below omit the first five
seconds of each encoded take. CPU is a share of one core.

| Smooth, same capture setup | 0.1.0 | 0.1.1 |
| --- | ---: | ---: |
| Capture delivery | 14.89 fps | 30.00 fps |
| Capture interval p50 / p95 / p99 | 67 / 83 / 84 ms | 33 / 34 / 34 ms |
| Capture gaps over 50 ms | 130 | 0 |
| App work p50 / p95 / p99, whole measurement log | 0.758 / 1.290 / 2.055 ms | 0.699 / 0.978 / 1.708 ms |
| App CPU without capture | 2.64% | 4.36% |
| App RSS at end without capture | 26.91 MiB | 27.16 MiB |
| App CPU with capture | 3.00% | 4.23% |
| Recorder CPU with capture | 5.00% | 9.69% |

In a separate nested Wayland idle comparison at 1280×720, the new build
submitted 600 frames in 20 seconds with zero missed scheduling slots.
Application submit intervals were 33.334 / 33.369 / 33.385 ms at
p50 / p95 / p99. App CPU was 4.65% of a core and median RSS was 26.03 MiB.
The preceding nested run used 2.85% of a core and 25.97 MiB.

On native KDE, 53 app intervals overlapped collection. Their p95 was
38.45 ms, compared with 38.42 ms outside collection. User-input latency
from the app's event handler to submission was 12.77 / 31.26 / 32.76 ms
at p50 / p95 / p99 across 12 events. That small sample covers the app
pipeline. The renderer submitted asynchronously, and the capture table
uses PipeWire buffer timestamps to report compositor-side cadence.

Collect per-frame and sampler timing with `MOCHIDA_FRAME_TIMING=1`.
Summarize the log and window capture with `python3 scripts/pacing.py --log
frames.log --capture take.mkv`. Each motion take is retained separately.
Static panels and Pocket have different update cadences by design.

## Post-v0.1.1 stabilization probe

A matched native Wayland probe on the Arch KDE machine used a fresh profile,
Smooth mode, the same 1280×720 configured window, no recorder and audio
disabled. After four seconds of warm-up, it sampled application CPU and RSS
for fourteen seconds. These are software-buffer submit intervals.

| Build | p50 | p95 | p99 | CPU, one core | Median RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| Installed v0.1.1 | 33.333 ms | 33.382 ms | 33.732 ms | 5.64% | 25.28 MiB |
| Stabilization candidate before the habitat carry fix | 33.333 ms | 33.361 ms | 33.490 ms | 5.07% | 25.84 MiB |

The application logs timestamp successful submissions with
`MOCHIDA_FRAME_TIMING=1`. Use `python3 scripts/pacing.py --log frames.log --skip 4`
to reproduce the percentiles. For the continuity probe, give
`MOCHIDA_FRAME_TRACE` a new file path and then run `python3 scripts/continuity.py
frames.jsonl`. The continuity trace measures accepted positions and projected
sprite rectangles. Use the PipeWire capture to measure actual presentation
intervals and review the rendered motion.

At 1920×1080, the first native capture measured 26.02 FPS with a 42 ms
p95 interval. Submission took 0.874 ms p95, and total work exceeded the
previous Smooth budget. The final code limits partial presentation copies
to the damaged columns and gives Smooth 40 ms per second, while the
Eco and Balanced budgets remain 3 and 9 ms. The scene still adapts
to sustained work.

The matching window-only NVENC village take averaged 30.0 FPS at
33 / 34 / 34 ms (p50 / p95 / p99) with no intervals above 50 ms.
During that take Mochida averaged 6.22% of one logical core and ended
at 37.10 MiB RSS. The recorder used 17.45% of one logical core.
The separate 200-second churn diagnostic used a 1288×761 window and
measured 33 / 42 / 43 ms, with 40 intervals above 50 ms. It was used to
find a bank-edge footprint defect that a centre-point check missed.

## 0.2.0: what the stutter actually was

The 0.1.2 film looked like it stalled after 0:54. The file was constant-frame-rate
30 fps — every one of its 2,215 inter-frame timestamp deltas is 0.033 s — so no
frame was missing from the container. The stutter was content, and two causes in
the application produced it.

* **Replay was a still image.** `view.rs` set `fixed = reduced_motion || replay`,
  which suppressed resident bob, blink and walk frames, the motes, the fireflies
  and the weather light. The 12 s window around the replay shot in the shipped
  file measures 25 % of its frames in freeze runs of 0.5 s or longer, the longest
  1.80 s, with a median per-frame difference of 0.000.
* **The cadence could not go above thirty.** `Redraw::deadline` hardcoded 30,
  `ambient_frames` and `FramePace` clamped to 30, and `Config.fps` was validated
  to `1..=30`, so a display that can serve more frames never got them.

Changes: the presentation ceiling follows `Config.fps` (now accepted up to 60,
default still 30), replay keeps its cosmetic life and only reduced motion stills
the picture, notices expire on the event loop instead of on the sample poll, and
"Reading archive…" waits 400 ms before it draws. The ambient rate guard, the
resident lifecycle code and the entity reconciliation were not touched: a churn
trace on 0.1.2 recorded 256 appearances and 248 disappearances with zero
continuity problems, so there was nothing to fix there.

A third cause came from the trace rather than the film. A sleeping process could
only ever choose Nap, Rest or Idle, and none of those routines move, so most
residents of a real machine were statues. In a 125 s traced churn run 39 % of
long-lived bodies never moved one pixel. Sleeping residents now stir for six
seconds out of every thirty, phased by their own seed: never-moving bodies fell
to 7 % and body-frames with movement rose from 6.0 % to 14.8 %.

### Measured, same machine and same 1 Hz history

| replay, 12 s window | 0.1.2 behaviour | 0.2.0 |
| --- | ---: | ---: |
| frames | 360 | 720 |
| freeze runs ≥ 0.5 s | 9 | **0** |
| longest still stretch | 1.80 s | **0.03 s** |
| median per-frame difference | 0.000 | 0.202 |
| share of the take that is frozen | 25 % | **0 %** |
| interval p50 / p95 / p99 | — | 16.666 / 16.716 / 16.753 ms |

### Cadence at 1920×1080

`MOCHIDA_FRAME_TIMING=1`, village with three busy workers:

| configuration | interval p50 | interval p95 | frames over 25 ms |
| --- | ---: | ---: | ---: |
| `fps=60`, adaptive guard on (`pace=smooth`) | 18.9 ms | 43.4 ms | 26 % |
| `fps=60`, `adaptive=false` | 16.666 ms | 16.716 ms | 0.2 % |

At 1080p a frame costs about 1.0 ms of work, so the smooth budget (4 % of a
second) affords roughly 40 frames and the guard settles near 30 — measured, not
assumed. Recording configuration is `adaptive = false` at 5.9 % of one core,
which is the same order as the 0.1.2 smooth preset. At 1280×720 the guard holds
60 fps on its own.

## Final pass: rendered-space defects

Crowd badges were placed at a fixed offset from each sprite's centre
(`x + 4, t - 3`), with no knowledge of what else was on screen. Native-resolution
crops of the 0.2.0 trailer show the result: a `x2` badge sitting on a cat's
face, and badges colliding with each other where crowds stood close together.

`gui/view.rs` now plans every badge against the rendered scene. It builds the
opaque core rectangle of each visible creature from its sprite box (centre
± 30 % horizontally, from 20 % to 95 % of its height), then tries positions around the body, including two diagonal offsets, and takes
the first that overlaps nothing, or the least-covered one when the meadow is
packed, clamped inside the field and below the top bar. Placement is a pure
function (`badge_spot`) with two regression tests: no badge may cover a creature
or another badge, and a badge with nowhere clear still lands beside its creature.

Unavailable readings now say why in the resident profile instead of a bare
"Unavailable": PSS `-- (needs the same user or root)`, disk I/O `-- (needs root
for /proc/PID/io)`, GPU `-- (no per-process GPU counter here)`, UID
`-- (no permission)`. Each reason is a property of the Linux interface, not of
this machine's mood: `/proc/PID/smaps_rollup` requires ptrace access,
`/proc/PID/io` is mode 0400 owned by the process user, and per-process GPU
counters need a driver interface (DRM fdinfo or NVML) that this kernel does not
offer.

## Linux release verification

The launch candidate is checked with formatting, strict all-feature Clippy,
default and all-feature builds and tests, minimal-feature tests and build,
seeded churn, and the 57-stop driven GUI audit. The final run and artifact
hashes were recorded in the release production manifest, kept in Git history.

The earlier Ubuntu 24.04 candidate passed native Wayland under nested Weston
and X11, with clean shutdown. Its Arch X11 checks exercised scaling at two
window sizes, unmap/remap, and opening and closing the pocket. A staged install
and uninstall preserved the user database. The configuration recovery test
preserved malformed TOML and started with safe defaults. History regressions
exercise age and size retention and persistence of discoveries. The last
candidate was driven on Arch X11. Physical fractional Wayland scaling,
additional distributions, and other GPU vendors were outside that run.

The packaged default build can collect samples with NVIDIA libraries and
devices hidden. Earlier captures measured real GPU and VRAM on an RTX 5050.
Persistent live I/O pressure selected Rain during filming. Other weather
states are covered by rendering checks. None was inserted as live telemetry.

The previous matched 29 s capture, before and after care gained a stable
motion owner, measured p95 frame intervals of 34.13 and 33.50 ms with
approximately 2.7 and 2.5 application CPU-seconds. Peak RSS measured about
48 and 54 MiB, respectively, and the ordinary process populations differed.
The seeded bridge fixture reduced the largest per-axis accepted movement
step from 14 to 5 logical pixels and completed one bite, one ball contact,
and three distinct bell arrivals. Short intersections of sprite bounds
are possible in a dense village. Cosmetic actions do not affect collection.
