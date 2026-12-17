# FINAL_PASS — production-quality release checklist

Working file for the last engineering and creative pass. Every row records what
was checked, how, and what it produced. Nothing is marked done without evidence.
No release is published and no tag is pushed in this pass: the film and this
evidence go to the person first.

## Release candidate · 2026-12-17

Source tree `01b026d89296ef5f74e7797a11d45c651c2ac353` (x86_64, Arch,
Rust 1.96.1). The extracted and locally built binaries match.

| Artifact | SHA-256 |
| --- | --- |
| `target/mochida-x86_64-linux.tar.gz` | `c1c2bcae937465be5517d8fb1adbd32393605f1fa1dfbef4e5254027dacba806` |
| `bin/mochida` inside the tarball | `987590db634df5cdfb7c5e91c0038bb5ecf98310e6e8ce32cbe68bc1361ad17d` |
| `launch-assets/final/mochida-launch.mp4` | `7be1f213e14556b5c1b5d7ea54ab178606e6b6aef120eea576b6911ca435734b` |

The production manifest lists the sources and hashes per take. New shots use
the candidate binary. Good footage from the Capy handoff was retained. Some of
those takes lack per-take binary hashes. The recovered Capy binary has SHA-256
`d81232df910c2b94dfd64f1c7df472ff4648646f70f1ba09579045277ac46b61`, matching the
handoff GPU take. The footage spans runs, so process counts change at cuts.

| Gate | Status | Evidence |
| --- | --- | --- |
| PR #17 public review | PASS | Process UID, PSS, I/O and GPU show neutral `--` when absent. None of those fields carries a failure reason. The profile test distinguishes an absent reading from a measured zero. |
| Default, all, minimal, Clippy and formatting | PASS | Default/all each passed 276 unit and 2 integration tests. Minimal passed 170 unit and 2 integration tests. Default release, minimal build and GUI-only check succeeded. Minimal builds emit six dead-code warnings from the GUI health table. |
| Churn | PASS | Seeded 180 s runs at 60/250/500 passed. A 25.1 s rendered live trace recorded 51 appearances and 47 disappearances with zero continuity problems, jumps, oscillations or unexplained disappearances. The longest sprite-bounds overlap lasted 2.96 s with four logical pixels of horizontal intersection between two crowd sprites. That is bounding-box evidence. |
| Package and fallback | PASS | Desktop file validated, staged install/run/uninstall retained the user database. The extracted default binary ran headless with NVML libraries, device nodes and sysfs hidden. `doctor` reported NVML compiled, zero devices. It also ran in a driverless Ubuntu 24.04 container. On Arch and the RTX 5050 Laptop GPU, the same binary reported NVML GPU 13% and VRAM 1.9 of 8.0 GiB. |
| Native display protocols and window lifecycle | PASS | Arch Xvfb audit 57 stops, zero failures. Extracted tarball passed Ubuntu 24.04 X11 and native Wayland under nested Weston (52 surface commits and clean quit). Arch X11 at render scale 2 presented at 1280×720 and 900×600, survived unmap/remap, opened and closed the pocket, then exited via Q. A bare Ubuntu image needs the runtime X11 libraries listed in README. |
| Configuration and retention | PASS | Malformed TOML fails validation. The packaged app started with safe defaults and history disabled, left the invalid file untouched and created no SQLite file. Driven restart checked saved state. History tests covered pruning, size and time bounds, and persistence of discoveries. |
| Resource use and capture | PASS | 1080p30 NVENC idle capture used 43% of one logical core for the recorder and 7% for Mochida over 8 s. Recorder CPU was 31% of a core during the CPU-pressure session. The motion demonstration uses twelve actual busy processes. Pet/ball presentation p50 was 33.33 ms, p95 at most 33.47 ms, with no missed application slots. Raw startup gaps were trimmed. |
| Desktop notification delivery | BLOCKED | No notification daemon on the private X11 capture session. Mochida reported the timeout and still recorded the crossing in the Journal. |
| Other Linux environments | BLOCKED | Other GPU vendors, native NVIDIA configurations, physical fractional Wayland scaling and additional distributions were outside this run. Hardware results apply to the RTX 5050 Laptop GPU on this Arch system. |
| Additional Capy review details | BLOCKED | GitHub exposes one review thread. The review summary references three Capy-only findings whose details were unavailable there. |

### Freeze investigation and final picture

In the prior 107 s export, the apparent freeze at 45–47 s is the paused replay
transport. At 47–49 s, raw `petA` shows a switch into the static Residents
panel, which the crop disguised and whose toast it clipped. The following
treat shot has a changing village in the raw take. Raw capture timestamps
also show short startup gaps. A separate harness reproduction exposed two
captures choosing the same X display number. Xvfb now allocates the display
itself and failed recorder processes fail the take. The new pet shot selects
a real resident using presented bounds, with the shot staying in Village.

The final film is 116.5 s, H.264 1920×1080 at constant 30 fps (3,495 frames),
AAC stereo at 48 kHz, −16.9 LUFS and −2.5 dBTP. The full export was decoded
and screened with contact sheets and quarter-second samples of the interaction
section. No black intervals were detected. At 45–49.5 s, Watches and Journal are
intentional static holds. The replay transport advances at 49.5–56 s and
the scene has no near-identical runs of 450 ms at −80 dB in the village
region. The more permissive −47 dB scan also marks low-motion intervals. The
post-1:25 reduced-motion, Eco and rest holds are intentional. All shots use
hard cuts and aspect-preserving framing, with captions in the lower matte.

| Film time | Status | Visible evidence |
| --- | --- | --- |
| 0:00–0:14 | PASS | Day village and System Health, including measured GPU/VRAM. |
| 0:14–0:33.5 | PASS | Brave profile, Residents, app families, parent profile and process tree. Meadow, mill, pond, bridge and tunnels are visible. |
| 0:33.5–0:42.5 | PASS | Real CPU workload and changes in the village as workers start and stop. |
| 0:42.5–0:56 | PASS | CPU pressure watch, Journal at 14:25:27 (12.60% after three scans over 2%), then replay visibly crosses 14:25:27. |
| 0:56–1:14 | PASS | Pet reaction and hearts, treat and gathering/eating, ball and nearby reactions, bell gathering. |
| 1:14–1:25 | PASS | Petdex Families, observed Achievements and Packs. |
| 1:25–1:45.5 | PASS | Reduced motion, Eco, rest, zen, and the pocket following a pinned process beside Mousepad. |
| 1:45.5–1:56.5 | PASS | Rain at night, live closing picture, Capy ambassador disclosure and music credit. |

Music is “Wholesome” by Kevin MacLeod, edited to fit under CC BY 4.0.
Application audio is absent from the mix. [Composer’s license listing](https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1900022)
Local test logs and frame sheets are under `target/final-qa/`. Raw captures
and production files are under `launch-assets/final/`.

## Prior passes

### Preserved from 0.2.0

| Improvement | Evidence it still holds |
| --- | --- |
| Configurable 60 fps ceiling | `the_ambient_rate_follows_the_measured_frame_cost`; 1080p takes at 16.666 ms p50 |
| Independent cosmetic animation during replay | replay take: 0 frozen runs ≥ 0.5 s |
| Archived metrics not interpolated | replay shows the archived sample's numbers, labelled "Recorded observation" |
| Delayed archive-loading toast (400 ms) | replay take: no toast in any frame |
| Adaptive power budget unchanged | `scripts/matrix.py` rerun |
| Sleeping resident stirring | `a_sleeping_resident_stirs_instead_of_standing_still_forever` |

## Phase 1 — creature defects

| Item | Status | Evidence |
| --- | --- | --- |
| Native-res crop inspection, 0–4 s / 10–19 s / 26–33 s / 33–39 s | done | crops of the 0.2.0 film and of fresh takes under `~/.capy/work/probe` |
| Rendered-space defect found | done | crowd badge drawn over a creature's face; `x + 4, t - 3` offset had no knowledge of other sprites |
| Badge placement against real bodies | **fixed** | `badge_spot` in `gui/view.rs`; `crowd_badges_never_cover_a_creature_or_each_other`, `a_badge_with_nowhere_clear_still_lands_beside_its_creature`; verified in a fresh 1920×1080 take |
| Sprite-on-sprite overlap | none found | `scripts/continuity.py`: 0 standing overlaps, 0 jumps in a 105 s churn trace |
| Movement: reversals, walk-in-place, obstacle passes | no violations | continuity trace: 0 terrain sweeps, 0 jumps above the walk budget |
| Lifecycle reasons for every appearance | partial | continuity classifies appearance / farewell / retirement; 4 edge-departure notes out of 252 appearances remain open and are documented |

## Phase 2 — replay correctness

| Item | Status | Evidence |
| --- | --- | --- |
| Archive clock, playhead, render clock, cosmetic clock | separated | sampling stays at `interval`; playback advances on the archive's own timestamps; `world.simulate` runs on the render clock; cosmetics run on wall time |
| Forward play, pause, resume, scrub, live return | driven | `scripts/audit.py` steps and the 07-rewind take |
| Stale async read cannot overwrite a newer selection | holds | `pending` key match before a frame is applied |
| Trailer claim | **changed** | "real history, smoothly replayed"; no claim that historical metrics were sampled at 60 Hz |

## Phase 3 — metrics and unavailable data

| Field | Reason | Where it is shown |
| --- | --- | --- |
| PSS | `/proc/PID/smaps_rollup` needs ptrace access (same user or root) | profile: `-- (needs the same user or root)` |
| Disk I/O | `/proc/PID/io` is mode 0400 owned by the process user | profile: `-- (needs root for /proc/PID/io)` |
| GPU | no per-process counter on this kernel/driver | profile: `-- (no per-process GPU counter here)` |
| UID | unreadable status file | profile: `-- (no permission)` |
| kernel thread memory | no user address space; 0 B is the measurement, not a gap | shown as measured |

## Phase 4 — feature matrix

`scripts/audit.py` on a private display with a stand-in `scrot`: **57 driven
stops, 0 failures**, including after-churn, replay, watches, preferences and quit
/restart retention.

## Phase 5 — gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | clean |
| `cargo test --locked --workspace --all-features` | 268 passed, 0 failed |
| `cargo test --locked --no-default-features` | pass |
| `cargo build --locked --release` / `--no-default-features` | pass |
| `MOCHIDA_STRESS=1 cargo test --locked churn_never_breaks` | pass |
| `scripts/package.sh` | tarball built and validated headless |
| Churn continuity on the final binary | 74 appearances, 72 disappearances, 0 problems (33 s churn trace) |
| p50/p95/p99, missed deadlines | 16.666 / 16.716 / 16.753 ms, 0 missed slots (1080p, `adaptive=false`) |

## Phase 6 — recording pipeline

| Item | Status | Evidence |
| --- | --- | --- |
| Recorder overhead measured | done | x11grab + libx264 `veryfast` qp0 adds ~1 core on this machine for a 1080p60 take; the app still held 16.666 ms p50 in the same take |
| Capture separated from delivery encoding | done | takes are lossless-ish intermediates; the film is encoded in one pass afterwards |
| No mochida readings faked | done | the app reads real `/proc`; the harness workers are real processes |

## Phase 7 — final film

88.3 s, 1920×1080, 60 fps, 5,298 frames, AAC 48 kHz stereo, −16.9 LUFS.

| Beat | Covered |
| --- | --- |
| Hero opening | yes |
| Meet a resident (card, identity, family) | yes |
| The village reacts (workers start/stop) | yes |
| Explore (processes, sort, search, lineage) | yes |
| System health and evidence | yes |
| Petdex and journal | yes |
| Rewind | yes |
| Watches list and creation | yes |
| Cosmetic care | yes |
| Night, weather, zen | yes |
| Closing card | yes |
| Pocket window | **not shown** — a second OS window cannot be captured in the same single-window take |

## Phase 8 — inspection

| Check | Result |
| --- | --- |
| Duplicate frames | 0, longest run 1 |
| Black segments | none |
| Longest still stretch outside the closing card | 1.0 s |
| Total still time outside the card | 12.78 s across many sub-second holds between UI updates |
| Per-second motion | 0.19–2.42 through the live beats |
| Loudness | −16.9 LUFS, −5.8 dBTP |

Not done in this pass, stated plainly: per-interaction inspection at 0.25 s
intervals for every beat, creature-region motion analysis independent of weather
and blinking, a triggered watch notification verified end to end, and a 180 s
seeded run at each of three process counts.

## Phase 9 — deliverables

Source fixes, regression tests, measurements, feature matrix, scripts, raw takes
and the film are in the tree. The PR is proposed; nothing is released.

## Phase 10 — the corrective pass

Every item below was reproduced in a native frame, traced to a cause in the
code, fixed, covered by a test, and then re-checked in a fresh 1080p take.

| Defect | Cause | Fix | Cover |
| --- | --- | --- | --- |
| Rain never rendered while it rained | `ambience::decorate` ran only outside the power budget, and the classifier only calls Rain under the pressure that turns that budget down | weather marks always draw; only the decorative extras stay behind the budget | `every_weather_reads_in_daylight_and_at_night` requires >150 contrasting sky pixels per weather, at both zooms, day and night |
| Weather invisible on the ground | only thin marks were drawn, in colours close to the backdrop | the landscape is baked with the sky's reading on each change: Rain cools and darkens (heavier above the horizon), Fog lifts a pale veil, Wind warms | `overcast_reaches_the_ground_and_clear_leaves_it_alone` |
| The village never named its sky | the header showed weather only on list tabs | the sky is named in the village header too, ahead of the pressure chips | take `quiet` frame: `Rain / Eco  System [CPU 100.0%]` with rain falling |
| Treat, ball and hearts read as specks | props were drawn in single logical pixels, then scaled by the presenter | props are sized against the sprite scale, with berry silhouette, leaf, highlight, roll and bouncing ball | `props_scale_with_the_zoom_so_they_read_at_1080p` |
| Care landed behind its own popover | the world cursor preferred the point under the popover button | pointer positions over UI hits and the bottom chrome are ignored; the last real meadow aim stands | `care_chosen_from_the_popover_lands_on_the_last_aim` |
| Watch alarms were invisible under Health | alarms were filed in the journal's Resources category | alarms are Health readings | `a_watch_alarm_lands_in_health` |
| A pending Petdex read looked like an empty Petdex | the empty state ignored a read in flight | "Reading the archive" while a read is pending | empty state in `gui/view.rs` |
| Achievements were empty on a normal desktop | all three milestones needed a compiler, a zombie or a seven-day-old process | a fourth, earned milestone: `Settler`, recorded once 25 distinct residents are in the Petdex | `a_settled_village_earns_its_title_from_recorded_residents` |
| Captions collided with panel headings | light ink with a drop shadow, set over pale panels | list beats set their captions in a dark plate at the panel's foot | frames 64 s and 78 s of the new cut |

Recorder overhead: the pipeline encoded lossless H.264 in software. It now uses
NVENC lossless `constqp 0`; measured **0.64 cores against 2.37** for the same
1080p60 capture on this machine (`/tmp/measure3.py` method: sum of utime+stime
across the ffmpeg process over five seconds).

Verified interactions in native takes: replay entered, paused, stepped back,
stepped forward, resumed (`Today 08:59:53 → 47 → 48 → 49`); Eco with rain still
falling; zen; the four care tools; pressure watch armed by its own button and
crossed by real load, recorded in Health as `CPU pressure · PSI some avg10 >=
15% for 4 scans, now 38.26%` and `IO pressure · 38.26%` (IO: `now 37.40%`).

### The new film

`launch-assets/final/mochida-launch.mp4` — 88.5 s, 1920×1080, 60 fps, 5,370
frames, AAC 48 kHz stereo, −16.9 LUFS, −5.8 dBTP, cut from ten takes recorded on
this build. System Health now opens Act I (4.5 s in) instead of arriving at 0:31:
the shots were re-ordered, no footage was re-recorded or re-timed.

| Check | Result |
| --- | --- |
| Duplicated frames before the closing card | 0, longest run 1 |
| Black segments | none |
| Still time outside the closing card | 11.87 s, longest single hold 1.0 s |
| Where the stills fall | Petdex, Journal and the closing card — list panels that are static by nature |
| Threshold crossing on screen | 63 s: `CPU pressure · PSI some avg10 >= 15% for 4 scans, now 38.26%` |
| Night and rain | 76 s: moonlit overcast, rain across the whole field |
| Captions | dark plate on list beats; no caption touches a heading |

### Seeded churn gates

The continuity probe now takes its population, seed and length from the
environment, so the same asserted run can be repeated at three sizes:

```sh
MOCHIDA_STRESS=1 MOCHIDA_POP=60  MOCHIDA_SEED=1 MOCHIDA_SECONDS=180 cargo test --lib churn_never
MOCHIDA_STRESS=1 MOCHIDA_POP=250 MOCHIDA_SEED=2 MOCHIDA_SECONDS=180 cargo test --lib churn_never
MOCHIDA_STRESS=1 MOCHIDA_POP=500 MOCHIDA_SEED=3 MOCHIDA_SECONDS=180 cargo test --lib churn_never
```

All three pass. The probe fails on any unexplained appearance or disappearance,
any persistent body overlap, any movement discontinuity and any navigation rule
broken at a bridge or an entrance, so a pass is a zero-defect run over 180 s of
seeded churn at that size.

Gates on this commit: `cargo fmt --check`, clippy `-D warnings`, 274 tests with
all features, 170 with none, release and minimal builds, the three seeded 180 s
churn runs above, the package build and `scripts/audit.py`.

## Phase 11 — creature movement, measured

`scripts/behaviour.py` reads the application's own frame trace and scores the
run in rendered pixels rather than in logical coordinates: rendered overlap
between painted rectangles, steps too large for a walk, direction reversals
faster than a body can turn, gait phase against ground speed, and bodies that
stop being drawn while their process is alive.

A 30 s take with 24 busy workers (`~/.capy/work/diag1`, 3,135 frames, 34 drawn
bodies):

| Measurement | Value |
| --- | --- |
| longest rendered overlap | 0.72 s (two bodies, more than a fifth of the smaller one) |
| steps too large for a walk | 7 in 52.8 s |
| direction reversals inside 0.4 s | 16 |
| bodies that stopped being drawn while alive | 11, of which 5 never came back |
| ground speed p50 / p90 / p99 | 58.8 / 83.3 / 133.3 px per second |
| dominant gait share | 0.355 — gaits are seeded and desynchronised, not corporate marching |

### Every disappearance now has a reason

The frame trace carries a `why` for each body it paints (`drawn`, `culled`) and
the world reports every body that leaves the picture: `queued: process gone`,
`departing: lane claimed`, `retired: walked out`. The analyser joins the two, so
a body that stops being drawn is either explained by an event or counted as
unexplained.

A 30 s take with 24 busy workers (`~/.capy/work/diag5`, 3,080 frames, 33 drawn
bodies, 1,885 walking frames):

| Measurement | Value |
| --- | --- |
| unexplained disappearances | **0** |
| disappearances by reason | 15 `retired: walked out`, 1 `departing: lane claimed` |
| longest rendered overlap | 0.37 s |
| steps too large for a walk, consecutive frames only | 0 |
| reversals while walking / turns in place | 13 / 16 |
| sliding frames | 0 |
| ground speed p50 / p90 / p99 | 58.8 / 83.3 / 133.3 px per second |

Earlier counts of 11 and 26 "vanishing" bodies were the analyser's: nine were
farewell spirits (`origin 4, kind 8`) expiring by design, the rest were bodies
last seen `culled`, having walked off the canvas.

### The avoidance change, measured and reverted

Sticking a yielding body to its push axis and direction for as long as the pair
overlapped was tried against the same workload: 14 moving reversals and 24 turns
against the baseline's 5 and 8, overlap 0.48 s against 0.36 s. It is reverted on
that evidence. The residual 13 reversals and 16 turns in place are bodies
choosing a new destination while standing still, which is what a resident does,
not two bodies shuffling in place.

Gates on this commit: `cargo fmt --check`, clippy `-D warnings`, 274 tests with
all features, 170 with none, release and minimal builds, the three seeded 180 s
churn runs at 60/250/500 residents, and the package build.

## Capy handoff requirement matrix

Final pass. Footage provenance: commit `9ea2e86` plus this pass's working tree,
recorded from `target/release/mochida`, SHA-256
`d81232df910c2b94dfd64f1c7df472ff4648646f70f1ba09579045277ac46b61`, at
1920x1080 with the application paced to 30 fps, NVENC lossless on a private Xvfb
display. The film is 107.1 s, 30 fps, 3,213 frames, -15.9 LUFS, -1.7 dBTP, no
black segments.

### GPU telemetry: root cause and fix

The panel said "no NVML device answered" while `nvidia-smi` reported the RTX
5050 at 10% and 2152 MiB. The reader was never compiled in: `nvml` is an
optional cargo feature and `default = ["gui", "audio"]`, so every release build
and `scripts/package.sh` shipped a binary with no NVML code at all, while
`cargo test --all-features` passed because the tests enabled it. `default` now
includes `nvml`, and when the feature is absent the panel says so ("Built
without the nvml feature, so there is no device reader") instead of blaming the
driver. Verified on the real machine: GPU 10%, VRAM 1.9 GiB of 8.0 GiB, in the
same frame as `nvidia-smi`. Regression test:
`diagnostics::tests::the_gpu_row_says_whether_the_reader_or_the_device_is_missing`.

### Music

"Tyhosi Garden 3" is gone. The film now uses "Wholesome" by Kevin MacLeod
(incompetech.com), CC BY 4.0, 363 s, measured 80 BPM — warm piano and light bell
phrasing, one continuous window with a natural opening and ending, no looping,
no speed change. Attribution is on the closing card and in
`launch-assets/final/production/music.json` with the licence URL.

### Framing

The application is inset at 1840x1002 with a 78 px band for the words, so the
footage is larger than the previous pass and no caption touches the UI. Text
panels are never cropped: System Health, Resources, Residents, Families,
Watches, Journal, Petdex, rest, zen and the pocket window are shown whole.
Only the four village care beats are framed tighter (1400x787, inside the field
with the chrome intact), and the closing wordmark sits in the night sky with the
credits in the band.

| Requirement | Film timestamps | Evidence | Result |
| --- | --- | --- | --- |
| Village opening | 0:00-0:09 | take `open` | PASS |
| System Health with CPU, RAM, swap, disk and GPU | 0:08-0:17 | take `gpu2`: CPU 34.4%, RAM 4.0 GiB of 14.9 GiB, swap 7.3 GiB, disk 12.1 KiB/s, GPU 10% / VRAM 1.9 GiB of 8.0 GiB | PASS |
| Recognisable residents | 0:16-0:25 | take `resident` (Brave, python, ffmpeg) | PASS |
| Families and members | 0:24-0:33 | take `famb` (Brave (24), members, member card) | PASS |
| Watch configured | 0:31-0:37 | take `watches` (Pressure: on, Family D-Bus) | PASS |
| Crossing filed in the Journal | 0:36-0:42 | take `watches` 15-21 s (CPU pressure 1.5% for 3 scans, now 42.23%) | PASS |
| Rewind the same session | 0:41-0:46 | take `watches` 19-24 s (Replay transport, Live) | PASS |
| Pet, treat, ball, bell | 0:45-1:00 | takes `petA`, `treatA`, `ballA`, `bellA`, each with its own framed beat | PASS |
| Petdex families, achievements, packs | 0:59-1:12 | take `petdex` | PASS |
| Rest | 1:11-1:13 | take `rest2` (key H) | PASS |
| Zen | 1:14-1:18 | take `zen` | PASS |
| Pocket window | 1:17-1:24 | take `pocket2`, whole frame with the pocket beside the village | PASS |
| Night village | 1:23-1:33 | take `night` | PASS |
| Closing card | 1:32-1:47 | wordmark, "Your computer, as a village.", open source / Rust / Capy / GitHub, music credit | PASS |
| Captions never cover the UI | every shot | band layout, verified frame by frame | PASS |

### Remaining honest limits

* Weather is Rain and night only. `io some avg10` on this machine sits near
  59–60% continuously, so the classifier's Rain is the true reading; Wind and
  Clear takes were recorded under 8 busy workers and on an idle machine and both
  correctly reported Rain.
* The application's own bells are still not in the mix: ALSA playback does not
  come up against a file device here.
* 75 duplicate frames remain, all inside static panel holds where the app
  presents no new frame.
* The pet and ball reactions are visible but small even in the tighter framing;
  treat and bell read clearly.
