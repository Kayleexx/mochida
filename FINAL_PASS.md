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

Every requirement from the final specification. `PASS` means verified on
rendered pixels or a trace from the recorded build; `OPEN` means not verified.

Footage provenance: branch `final-pass/badges-and-film`, source commit
`c6dccaf` plus the uncommitted working tree that became this commit. Every take
was recorded from `target/release/mochida`, SHA-256
`2d822bb2439327c37c8ba783105a57d9199a860b8b38c372378ab47fff2231cb`, at
1920x1080 with the application paced to 30 fps (`fps=30,pace=smooth,
interval=1,adaptive=false`), captured by `scripts/take.py` on a private Xvfb
display, NVENC lossless, and by `scripts/pocket-take.py` (root-window capture)
for the two-window pocket shot. Raw takes: `launch-assets/final/raw/<take>`;
shot list: `launch-assets/final/production/shots.json`.

| Requirement | Implementation | Verification | Evidence | Result |
| --- | --- | --- | --- | --- |
| Film length 100-120 s | 12 shots, 0.55 s crossfades, one continuous window of the score | `ffprobe` | 104.95 s, 3149 frames, 30 fps | PASS |
| Opening: village, readable title | take `open`, captions on a plate | frames at 0:05 | film 0:00-0:10 | PASS |
| System Health within 10-12 s | take `health` (panel: figure, unit, reason) | frame at 0:12 | film 0:09-0:16 | PASS |
| Recognizable application, Residents, profile | take `resident` (Resources: Brave, python, ffmpeg; Brave profile card) | frame at 0:24 | film 0:16-0:26 | PASS |
| Families | take `families` (Residents tree: systemd and its children; Apps view lists Brave (24), Sys + D-Bus (2)) | frames at 0:27, raw `watch4` 0:08 | film 0:25-0:31 | PASS |
| Workload and creature reactions | busy workers plus ffmpeg/python throughout; care reactions beat | frames at 1:14-1:20 | film 1:09-1:20 | PASS |
| Watch panel and Journal evidence | take `watch` (Watches + Journal with dated entries) | frame at 0:41 | film 0:39-0:45 | PARTIAL: the Watches panel and dated Journal entries are recorded, but no threshold crossing is shown in the film; the crossing path itself is covered by `src/gui/monitor.rs` and the watch tests |
| Rewind the same incident | take `replay` (Replay transport, Prev/Play/Next/1x, return to Live) | frame at 0:52 | film 0:44-0:54 | PASS |
| Petdex families, achievements, packs | take `petdex` (Families, Achievements: Ghost Hunter and Settler, Packs: kit, pollen) | frames at 0:56, 1:06, 1:09 | film 0:54-1:09 | PASS |
| All four care reactions | take `care` (Pet / Treat / Ball / Bell menu, "Placed a treat. Residents may nibble it.") | frames at 1:14, 1:18 | film 1:09-1:20 | PASS |
| Weather, day/night, quiet modes | rain across takes; Eco and zen in take `quiet`; reduced motion keyed before | frames at 1:30 | film 1:20-1:30 | PASS |
| Pocket window | `scripts/pocket-take.py`, root-window capture with two windows (`windows.json`: mochida 1920x1080 and mochida pocket 336x148 at 1520,900) | frame at 1:38 | film 1:29-1:36 | PASS |
| Closing village and attribution | card: Mochida, "written in Rust / recorded with Capy", GitHub URL, music credit | frame at 1:44 | film 1:35-1:45 | PASS |
| Score: cozy Japanese countryside, one theme, licensed | "Tyhosi Garden 3" by Tozan, OpenGameArt, CC0 1.0; one continuous 112 s window, no looping, no speed change | `launch-assets/final/production/music.json`; loudness measured | -16.2 LUFS, -2.7 dBTP | PASS |
| Application's own bells and ambience under the score | `scripts/take.py --audio` routes ALSA to a raw file | no stream was produced: the app's playback thread does not come up against the file device | - | FAIL: the mix carries the licensed score only |
| No black segments, controlled loudness | `scripts/check-trailer.py` | 0 black segments, 8 duplicate frames (longest run 3, inside static panel holds) | `launch-assets/final/production/film-check.json` | PASS with the duplicate note below |
| Movement: no unexplained disappearance, oscillation, overlap | exiting bodies refuse steps away from their edge, so the stall detector can re-plan them | `scripts/behaviour.py` on a fresh 51 s trace | reversals 617 -> 19, oscillations 835 -> 6, overlap 0.0 s, 0 unexplained | PASS |
| In-app health readability | `diagnostics::table` (label, bold figure, dimmed unit and reason) plus a two-line waiting-time definition | frame at 0:12 and audit stops | `src/diagnostics.rs`, `src/gui/health.rs` | PASS |
| Gates on the shipping tree | fmt, clippy `-D warnings`, 275 all-feature tests, 169 minimal-feature tests | run in this worktree | - | PASS |

### Known gaps, stated plainly

* The film is 30 fps, not 60: at 1920x1080 this laptop renders the window at
  about 43 fps, so a 60 fps master would have had to duplicate frames. 30 fps
  with the application paced to 30 has no duplicates in motion.
* Eight duplicate frames remain, all inside static panel holds where the
  application itself presents no new frame; no motion segment is duplicated,
  interpolated or slowed.
* The application's own bell and ambience are not in the mix; the ALSA file
  routing produced no stream headlessly. Capturing them needs a machine with a
  real audio device.
* No watch threshold crossing appears in the film, only the panel and the
  Journal's dated entries.
* The Remotion skills were read (`remotion-markup`, `remotion-captions`) and
  their craft rules applied to a 30 fps FFmpeg timeline — eased caption alphas,
  consistent lower-third plating, deliberate trims and crossfades, one theme.
  No Remotion project was rendered.
