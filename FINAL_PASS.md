# FINAL_PASS — production-quality release checklist

Working file for the last engineering and creative pass. Every row records what
was checked, how, and what it produced. Nothing is marked done without evidence.
No release is published and no tag is pushed in this pass: the film and this
evidence go to the person first.

## Preserved from 0.2.0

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

## Requirement matrix (final release candidate)

Every requirement from the final specification, with how it was verified and
where the evidence lives. `PASS` means verified on rendered pixels or a trace
from this build; `FAIL` means a real gap; `OPEN` means not yet verified.

| Requirement | Implementation | Verification | Evidence | Result |
| --- | --- | --- | --- | --- |
| Driven QA audit | `scripts/audit.py` captures the window itself and clamps the size to the display | full run against the release binary | `~/.capy/work/audit2` (57 PNGs) | PASS — 57 stops, 0 failures |
| No unexplained creature disappearances | trace `why` per body + world events (`queued`, `departing`, `retired`) | `scripts/behaviour.py` joins them | `~/.capy/work/diag5/tr.csv` | PASS — 0 unexplained of 16 |
| No avoidance oscillation | analyser flags two reversals inside 400 ms | same run | `diag5` | PASS — 0 oscillations; 13 moving reversals, 16 turns in place |
| No persistent rendered overlap | rendered bounds intersected per frame | same run | `diag5` | PASS — worst 0.37 s |
| No sliding / walking in place | gait frame against ground speed | same run | `diag5` | PASS — 0 frames |
| No steps too large for a walk | consecutive-frame displacement | same run | `diag5` | PASS — 0 |
| Cave navigation preserved | `pack_tunnel_moves_and_display_cost_are_bounded` | unit test | `src/world.rs` | PASS |
| Weather: every class visible, at night and in Eco | marks always drawn; landscape baked with the sky's reading | `every_weather_reads_in_daylight_and_at_night`, `overcast_reaches_the_ground_and_clear_leaves_it_alone`; takes `quiet`, `care7` | `src/ambience.rs`, `src/art.rs` | PASS |
| Petdex families, achievements, persistence | dex table + `Settler` milestone at 25 residents | `a_settled_village_earns_its_title_from_recorded_residents`; take `06-petdex` | `src/history.rs` | PASS |
| Watch threshold crossing → Journal | PSI gates, Health category | take `08-watches`: `CPU pressure … now 38.26%` | `launch-assets/final/raw/08-watches` | PASS |
| Care: pet, treat, ball, bell | visible reactions, aim fixed, props sized | takes `careA`, `care6`, `care8` | `~/.capy/work/care*` | PASS |
| Replay scrub / pause / resume | archived timeline | take `rep`: `08:59:53 → 47 → 48 → 49` | `~/.capy/work/rep` | PASS |
| Quiet modes: zen, Eco | keys `.` and `l` | take `quiet` | `~/.capy/work/quiet` | PASS |
| Quiet modes: reduced motion | key `m` | take `quiet` at 8.2 s | `~/.capy/work/quiet` | PASS |
| Quiet modes: pocket window | second OS window | not captured: needs desktop-level capture | — | FAIL |
| System Health readability | panel with labelled rows, PSI, top tasks, evidence banner | audit stop 43 at 1280×720 and film frame at 8 s (1920×1080) | `audit2/43-health-detail.png` | PASS |
| Panel clipping / truncation sweep | one explanatory line truncates with an ellipsis by design | audit stops 11–50 at 1280×720 | `audit2` | PASS with one intended ellipsis |
| Fresh final trailer from the release binary | not recorded yet; the cut in the tree is from the same build but re-ordered, not re-shot | — | `launch-assets/final/mochida-launch.mp4` | FAIL |
| Commit and binary hashes beside the footage | not yet recorded | — | — | FAIL |

### Continuation state

`main` is untouched; the branch is `final-pass/badges-and-film` at `1e66273`,
pushed, with `cargo fmt --check`, clippy `-D warnings`, 274 tests all-features,
170 with none, both builds and the three seeded 180 s churn runs green. The
driven audit is green for the first time on a real capture.

To finish: record the pocket window with a desktop-level capture, add the commit
and binary SHA-256 next to every take, shoot the 100–120 s film from that
binary against the agreed storyboard, and complete the frame-by-frame audit of
the result. Nothing is merged, tagged or released.
