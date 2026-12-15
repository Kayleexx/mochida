# Frame pacing and the final Linux pass

This is the measurement and root-cause record for the last refinement before the
cross-platform port. Everything below is from this VM (4 vCPU, Ubuntu 24.04,
Xvfb, ~300 owned `sleep` children) unless a row says otherwise.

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

Resident memory is the open item. The soak reports first 21,008 KiB, last
29,668 KiB, maximum 29,856 KiB — a growth of 8,660 KiB after warmup, which its
own harness flags as a failure. The trace oscillates rather than running away
(28.7 MB at 8 min, 26.1 MB at 17 min, 27.6 MB at 18 min, 29.9 MB at 42 min), and
it tracks the archive, which grew from 0.1 MB to 20.8 MB over the same hour.

A fixed-population control isolates the heap from the archive: eight minutes,
constant population, sampled every 15 s.

| build | RSS at 136 s | RSS at 486 s | PSS at 486 s |
| --- | ---: | ---: | ---: |
| history off | 25,028 KiB | 24,796 KiB | 19,277 KiB |
| history on | 27,088 KiB | 27,280 KiB | 21,079 KiB |

The control samples every 15 s; every fourth one is shown here, so the columns
are about 61 s apart and the last pair is 45 s apart:

| run | 15 s | 75 s | 136 s | 197 s | 258 s | 319 s | 380 s | 441 s | 486 s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| history off | 21,760 | 24,036 | 25,028 | 24,796 | 24,796 | 24,796 | 24,796 | 24,796 | 24,796 |
| history on | 23,536 | 26,780 | 27,088 | 27,120 | 27,128 | 27,280 | 27,280 | 27,280 | 27,280 |

In the samples shown, history off holds 24,796 KiB from 197 s onwards and
history on holds 27,280 KiB from 319 s onwards; the movement before those
points is +192 KiB for history on and −232 KiB for history off.

A third control at the default window size, same harness (history on, 200
children, 1,280x720), sampled every 15 s for six minutes and printed every
fourth sample plus the last:

| t (s) | 15 | 30 | 60 | 91 | 121 | 151 | 197 | 243 | 319 | 365 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| RSS (KiB) | 21,468 | 22,092 | 22,936 | 24,460 | 25,544 | 25,888 | 26,012 | 26,024 | 26,028 | 26,028 |

It settles at 26,028 KiB, first reached at 319 s and unchanged at the last
sample, which is 428 KiB over the 25,600 KiB budget with the archive enabled at
the default window size. The 365 s column is the last sample taken after the
six-minute window closed.

That is what a short control shows and no more: resident memory that stops
moving at a constant population over its last few samples.
Nothing here rules out growth that needs a longer run, a larger database or
churn — the 60-minute soak above is exactly that case.

Against the 25 MiB (25,600 KiB) budget, the history-on figure is 27,280 KiB at
eight minutes, so about 1,680 KiB over; without history 24,796 KiB is under it.
Memory also scales with the observed population (20.8–22.0 MiB at 300 processes
in the matrix, ~30 MiB once a churn phase pushed a long run past 500).

What is *not* explained yet: the slow drift on a long run with churn and a
growing archive. Candidate areas are the SQLite connection and the sample
retention path, neither of which the eight-minute control exercises with a
20 MB database. This is recorded as an open limit rather than claimed as met.

## Known limits, stated plainly

* No GPU presentation path exists. The evaluation in the render notes concluded
  that a GPU blit would help the present floor, but adding one now would mean a
  second rendering backend and a dependency surface the port should not inherit.
* Frame rate depends on the machine: fewer processes and faster syscalls leave a
  larger share for frames, and the closed loop will spend it.
* Nothing in this pass was verified on physical hardware (no battery, NVML, PSI,
  audio device, Wayland compositor or fractional scaling on this VM).
