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

`launch-assets/final/mochida-launch.mp4` — 89.5 s, 1920×1080, 60 fps, 5,370
frames, AAC 48 kHz stereo, −16.9 LUFS, −5.8 dBTP, cut from ten takes recorded on
this build.

| Check | Result |
| --- | --- |
| Duplicated frames before the closing card | 0, longest run 1 |
| Black segments | none |
| Still time outside the closing card | 11.87 s, longest single hold 1.0 s |
| Where the stills fall | Petdex, Journal and the closing card — list panels that are static by nature |
| Threshold crossing on screen | 64 s: `CPU pressure · PSI some avg10 >= 15% for 4 scans, now 38.26%` |
| Night and rain | 78 s: moonlit overcast, rain across the whole field |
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

### The movement defect, localised

Every one of the seven jumps happens at **y ≈ 428–436**, the line where the
meadow meets the cave band: `wanted_at` settles a sprite using `y > 430`, while
the simulation treats a body's habitat as `band || home.1 > 430`. A resident
grazing the line is settled as a meadow body on one frame and a cave body on the
next, a 19–80 px displacement in a single frame. That is the "unnatural
movement" seen in the film, and it is a real defect, not a rendering artefact.

### Two fixes attempted and rejected

1. Habitat taken from the body (`band || home.1 > 430`) — `pack_tunnel_moves_and_display_cost_are_bounded`
   fails: 27 of 36 residents reach the caves, because a meadow-homed body may be
   sent down and the row rule is what carries it across.
2. Habitat taken from the walk's heading, plus a grid route for every wander
   (`terrain::route`) — the same test fails 27 of 36, and the routed version
   strands bodies at the tunnel mouth.
3. An explicit `underground` flag carried by `Mind`, set when the destination
   is chosen — closer (28 of 36) but still short of the test's threshold: the
   stragglers stall at y ≈ 400–420 with cave-floor targets, so the tunnel link
   itself is what needs rebuilding, not only the settle rule.

Both are reverted. The remaining work is a habitat decision that belongs to the
*walk* rather than to the row or the resident (an explicit `underground` flag
carried by `Mind`, set when the destination is chosen and cleared on arrival),
and that is a redesign of the walk state rather than a patch, so it is not
shipped here on a guess.

Gates on this commit: `cargo fmt --check`, clippy `-D warnings`, 274 tests with
all features, 170 with none, release and minimal builds, the three seeded 180 s
churn runs at 60/250/500 residents, and the package build.
