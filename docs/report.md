# mochida 0.1 • implementation report

The native executable is usable offline. This is **not** full parity with every requested feature. See [actual display capture](valley.png), [build and controls](../README.md) and [exact checks and measurements](reproduce.md).

## Correction pass

Review of `80d380b` reproduced five failures and several adjacent risks.
Each repair has a regression that failed on the old head. Times and memory
below are from this VM; the paired GUI runs are repeated for variance.

| Reported issue | Root cause | Repair | Regression |
| --- | --- | --- | --- |
| A row drawn for PID 3 opened PID 1 after the process exited | Activity carried a mutable row index, and activation refreshed the list, then fell back to the first row | Rendered rows bind to `(boot, PID, start tick)` or the family key. Press and release must resolve to the same live target, otherwise the click is dropped with a message. A changed view, frame or boot invalidates the bindings | `exit_between_paint_and_click_does_not_select_row_zero`, `reuse_and_reboot_never_redirect_a_search_result`, `changing_contributors_keep_the_drawn_identity`, `stale_press_across_a_redraw_or_filter_is_cancelled`, `removing_a_family_never_expands_its_replacement` |
| One unrelated stale process silenced a family watch | A single global `identity_incomplete` flag reset every family | Coverage is scoped per family key (`uncertain_families`). Fresh, nonnegative contributions may prove additive thresholds; they cannot establish recovery, growth or absence. Global enumeration failure is distinct | `family_coverage_unrelated_stale_row_preserves_firefox_alert`, `partial_families_can_prove_high_subtotals_but_not_growth_or_recovery`, `global_enumeration_failure_breaks_streaks_and_absence_baselines` |
| Losing only `/proc/PID/exe` announced a disappearance | Attribution loss and process absence shared one state | Unreadable rows keep a scoped "unresolved" membership; only a missing row or changed start tick is absence. Previously known keys are re-verified before reuse | `family_coverage_exe_loss_is_not_departure`, `lost_positive_evidence_never_survives_as_a_fresh_match` |
| Two one-sample sessions 3 s apart counted 3 s of monitoring | Continuity was inferred from adjacent IDs, equal boot and time deltas | The writer records a verified predecessor edge in the indexed flags, requires a live monotonic clock agreeing with wall time, and treats reopen, failed write, interleaved writer, dropped record or discontinuity as a boundary. Legacy rows prove nothing | `coverage_break_reopen_is_not_three_seconds_of_monitoring`, `coverage_break_failed_write_cannot_bridge_samples`, `coverage_break_legacy_rows_are_not_proof_of_continuity`, `clockless_order_is_not_elapsed_coverage` |
| Volume preferences did not reach playback | The audio worker reads atomics only refreshed on toggle, weather or visibility | Preference edits call the same atomic path; the worker is not recreated and pause still mutes | `preference_levels_reach_the_same_worker_immediately`, `effects_only_preferences_respect_mute_and_pause` |

Additional defects found during the audit and repaired:

- Rest and pause could leave the main window unable to wake; a held click
  could rewrite a disposition; watch removal removed whichever rule was at
  the index rather than the one drawn. All three are covered by
  `companion_cannot_activate_a_hidden_view`, `watch_removal_uses_the_painted_key`
  and the existing rest/pocket tests.
- A lifetime watch could report absence when the PID was still listed but
  unreadable. Still-listed unreadable PIDs now count as unresolved.
- A partial reordering under a held pointer could redirect a group click;
  the target is re-resolved at release.
- The detached pocket's empty state restored nothing; it now returns.
- Rain could persist from replay into a live clear scene; the weather used
  for audio is read from the newest live sample.

### Audit

`scripts/scope.py` reproduces the apparent "CPU 100%, top task 1%" screen.
System CPU and process CPU each matched independent kernel counters
(maximum error 0.19 and 1.36 points). The two use different denominators:
system CPU covers every logical CPU, and a visible task is a share of one.
Four 550 ms children that started and were reaped between samples produced
56.4% system CPU with no process row, 56.2 points of it directly attributable
to the reaped children's waited-for time. With eight busy children the top
task showed 51–58% of one core while the total was 100%. Under `taskset -c 0`
the same work read 26% of four CPUs, matching the kernel's denominator.
Labels now say **all kernel CPUs** for the total and **of one core** for a
task. See [measurement scope](scope.md).

### Interface

The header is one compact bar: name, live/frozen/stale state and sample age,
then clickable system indicators with capacity context (`RAM 8.0/15.6 GiB`),
then Health, Find, help and Settings. "Why?" became **Health** and now opens
[System health](repaired/health-evidence.png) instead of a panel called
"Diagnostics". Residents gained creature sprites, aligned numeric columns,
readable state names, scope tags instead of a repeated "System service"
prefix, an `?` for unverified identity, and a low-density default
([normal](repaired/applications.png), [dense](repaired/dense.png)). Actions
are contextual: right-click or `O` opens a [menu](repaired/residents-menu.png)
with profile, family, village location, watches, favorite, copy PID and copy
readings. **Space** freezes the displayed list while sampling, archive and
watches continue. **J** lists [recently absent tasks](repaired/past.png) from
the bounded live trail and opens their last observation in replay.

## Everyday monitor

Based on the merged `9b8409b`. Earlier sections below are historical,
including their controls and storage behavior. See the [current controls](../README.md),
[reproduction commands](reproduce.md) and [accuracy checks](accuracy.md).

Actual captures: [Wayland village](everyday/wayland.png) ·
[Residents](everyday/applications.png) · [CPU panel](everyday/resources.png) ·
[Why?](everyday/why.png) · [While away](everyday/away.png).
These show the isolated guest, including a real Rust build during the CPU
capture. The screenshots are not the idle benchmark.

The four destinations and software renderer are unchanged. **Residents**
now separates applications, processes and service/kernel tasks. Expand
families, filter within groups and sort the observed members, including those
without an individual sprite. The inspector shows the basis for matches.
The collector keeps short-lived positive and negative identity results, not
command lines. A scope is an association, a service unit is not necessarily
one product, and an ordinary process name is not evidence of identity.
See [resolution limits](identity.md) and [subtotal semantics](residents.md).

**Resources** shows live kernel counters and a short, auto-scaled graph
with breaks for missing readings. **Why?** ranks observed consumers only
while requested and distinguishes pressure from usage. Missing PSI does
not turn utilization into proof of a slowdown. There is no per-process
network attribution. [Watches](watch.md) target a family key or a specific
boot, PID and start tick. **Away** summarizes a bounded recent window of
recordings, not time when the program was closed. A click opens a recorded
checkpoint. [History](history.md) keeps the existing schema; clearing just
history no longer erases the Petdex. The optional [second pocket](pocket.md)
is a native toplevel sharing both workers with the village.

Review caught a false family disappearance when identity coverage was
incomplete, lifecycle counts that didn't mention omitted events, incorrect
multi-pack arithmetic, a pocket rest/search keyboard trap, key repeats
confirming actions and stale preferences overwriting newer edits. The fixes
interrupt family comparisons, mark lower bounds, require comparable energy
counters for multiple batteries, preserve a wake path and guard explicit
saves. Revision checks detect earlier external edits, not a concurrent
writer racing the final rename. Preferences replace TOML comments.

**Deliberate limits:** no process signals or bulk actions. Desktop identity
is conservative; custom installations, shared interpreters, generic Electron
launchers, games and local AI jobs without specific evidence may appear
under the real short name. The desktop index uses system entries only.
There is no device discovery by probing other process roots. No physical
GPU, battery, temperature sensor, PSI workload, actual suspend, audio output,
desktop notification service or compositor stacking behavior was verified.
Hardware-dependent counters and notifications have fixture/failure checks,
not a hardware certification. There are no new Cargo dependencies.

### Matched live measurements

Ubuntu 24.04 Linux VM, four vCPUs, 1280×720 Xvfb, default release builds,
history and adaptive guard enabled. CPU is percent of one logical CPU.
Memory is median RSS / PSS in KiB; bytes are the temporary data directory.
The new release includes the CPU and RAM strip. No interactive workload
ran during the matched final sequence.

| Mode | Main CPU → new | Main RSS / PSS → new | Main bytes → new |
| --- | ---: | ---: | ---: |
| Village, 90 s | 1.71 → 2.01% | 20,194 / 15,229 → 22,376 / 17,451 | 454,656 → 503,808 |
| Headless, 25 s | 1.36 → 1.44% | 7,924 / 5,134 → 8,904 / 6,133 | 184,320 → 200,704 |
| Rest, 40 s | 0.42 → 0.47% | 19,056 / 14,151 → 20,792 / 15,827 | 122,880 → 131,072 |
| Churn, 20 s | 2.03 → 2.13% | 19,908 / 14,975 → 21,164 / 16,221 | 200,704 → 208,896 |

**The 90-second CPU target was missed by 0.01 percentage points.**
Rest and both memory targets passed. Counts were 300 on main and
300/300/299/299 on the new build. Both rest tests recorded 5 s intervals.
The new GUI spent about 1.265% on sampling, 0.200% on archiving and
0.544% on the main thread. Additional metadata probes and system readings
cost CPU; richer observations cost memory and archive space. Two earlier
GUI runs reached 2.06% and 2.08%. [Syscall investigation](reproduce.md)
led to the bounded sleeping-task optimization, not a lower frame cap.
These are individual observations, not evidence of a guaranteed budget.

Main → new first present 38.738 → 27.203 ms. The main 100-frame reports
showed 7/4/4/4 FPS, p50 660–802 µs and p95 868–1,094 µs. The new reports
showed 4 FPS, p50 843–877 µs and p95 1,163–1,213 µs. All reports showed
zero queued and lost samples.

**Separate watch soak:** 180.2 s, 298 tasks, 16 private lifetime watches
plus pressure rules. 1.96% CPU, RSS/PSS 22,578/17,678 KiB, approximate
VmHWM 22,768 KiB, 918,610 bytes including config. Seven 100-frame batches
at 4 FPS, p50 823–864 µs, p95 969–1,158 µs, no reported backlog or drops.
Median RSS in the first and last ten seconds was 20,466 and 23,174 KiB:
growth during this run, not proof of a leak or of an eventual plateau.
No 24-hour soak was run. The reproduction guide includes the longer test.

### Repaired performance

Same VM, same harness, default release builds, ~300 tasks, history and guard
enabled. Two matched GUI pairs and one run per other mode. CPU is percent of
one logical CPU; memory is median RSS/PSS in KiB.

| Build | GUI 90 s | GUI RSS/PSS | Headless 25 s | Headless RSS/PSS | Rest 40 s | Rest RSS/PSS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `9b8409b` | 1.73 | 20,728 / 15,744 | 1.48 | 8,092 / 5,331 | 0.50 | 19,232 / 14,251 |
| `80d380b` | 1.88, 1.92 | 22,098 / 17,090 · 22,560 / 17,592 | 1.40 | 8,904 / 6,127 | 0.55 | 20,576 / 15,608 |
| repaired | 2.03, 1.88 | 22,232 / 17,265 · 22,240 / 17,276 | 1.36 | 8,796 / 6,006 | 0.45 | 20,472 / 15,490 |

Repaired churn (20 s, 12 new children each second): 1.78% CPU, 21,136 /
16,136 KiB. The 180-second watch run (16 exact lifetime watches, pressure
rules) measured 1.78%, 22,702 / 17,712 KiB, HWM 23,164 KiB and a 918,610 B
archive, seven 100-frame batches at 4 FPS with p50 757–841 µs, p95 912–1,155 µs
and no reported queue or drops.

The repaired GUI sits **on** the 2% target rather than clearly under it: the
two pairs landed 2.03 and 1.88 against the old head's 1.88 and 1.92, which
is within the observed spread of ±0.08 points. Memory targets pass
(GUI 21.7 MiB, headless 8.59 MiB), as does rest (0.45%). The sampler is
unchanged in this pass apart from scoped bookkeeping; the added cost is
drawing the wider header and the frozen/trail state, and it was not measured
separately. These are single-session observations, not a budget guarantee.

### Synthetic and provider results

Times below are p50 / p95 in milliseconds. Both `benchmark` runs used
release builds with default features on this VM. These rows have no
application metadata, the same input as main; separate keyed tests follow.

| Operation | `9b8409b` | Everyday |
| --- | ---: | ---: |
| Group and place 300 | 0.039 / 0.056 | 0.011 / 0.016 |
| Record 300 | 2.430 / 3.743 | 1.972 / 3.585 |
| Group and place 10,000 | 1.506 / 1.667 | 0.146 / 0.303 |
| Record 10,000 | 17.815 / 46.084 | 10.332 / 38.375 |
| Replay 10,000 | 7.000 / 7.811 | 7.675 / 9.074 |
| Summary at 300 / 10,000 (medians) | unavailable | 5.947 / 76.346 |

Village motion needed only visible parent links, not a complete forest
every time. Storage now reuses known identities across adjacent committed
frames and invalidates on other writers. The 10k archive remained 5,722,112
bytes. Replay **regressed** on this run: it still inflates and validates an
entire frame with the larger process model. No causal attribution to one
field or regression guarantee from a single pair of runs. Summaries run
on request, not during rendering.

With 10k synthetic tasks and 100 application keys, refreshing Residents
took 0.562 / 0.757 ms collapsed and 2.328 / 2.646 ms expanded; tree order
1.109 / 1.246 ms, CPU process order 0.844 / 0.904 ms. These are model
operations, not 10k live procfs probes or end-to-end frame times. A
300-task identity fixture took 0.702 / 1.643 ms. Host probe medians in
microseconds: CPU 31, memory 37, swap 79, PSI 20, network 149, disk 143,
power 9, temperature 13. Combined with cached sensors 213 / 378 µs.
Separate timing loops are not additive; absent sensors measure failure
paths. See [provider semantics](system.md).

### Compatibility and verification

Local checks: `cargo fmt --check`, strict all-target/all-feature Clippy,
152 all-feature unit tests and two CLI integrations, 104 no-default unit
tests and two integrations, GUI-only check, rustdoc, license scan, release
build and dependency audit (1,650 advisories, 224 dependencies). The
three ignored measurements were executed separately in release mode.
GitHub workflow status and PR review are tracked remotely, not inferred
from these local checks.

`scripts/compatibility.py` started the old release under isolated XDG
directories, used its default config and recorded two observations. The new
binary validated that file, appended a third frame, produced a summary and
preserved every old JSON value in the export. SQLite reported `ok`, schema
2. Clear removed all checkpoints but kept the discovery count; reset removed
the collection. The test suite also covers older v1 migration and rollback.

Native Weston without `DISPLAY` committed 27 main-window surfaces in one
check. A separate test verified the second toplevel, rest, wake, removal
and main exit. Xvfb covered normal, 903×575 and 450×285 windows, search,
pointer selection, first-run dismissal, saving an exact lifetime watch and
geometry, repeated navigation, replay and pocket restore. An isolated
31.2-second X11 walkthrough was captured at 20 FPS. Its capture rate is not
mochida's redraw rate. No fractional-scale or physical monitor test.

**Interaction:** on a static panel at a four-FPS ceiling, 40 key-to-XDamage
observations changed from 1.97/2.46 to 1.92/2.46 ms p50/p95, including
the existing idle-frame and pocket restore checks. The latency harness
spaces telemetry samples 20 seconds apart and disables recording to avoid
mistaking an unrelated sample redraw for input. It measures presentation
notification, not physical display latency.

**Detached pocket:** consecutive 25-second X11 phases on the smaller
ambient guest workload, recording on, guard enabled, main ceiling 4 FPS,
pocket ceiling 8. Main only: 1.08% of one CPU, RSS/PSS 19,480/15,079 KiB.
With pocket: 1.32%, 20,304/15,805 KiB. Resting: 0.16%, 20,548/15,999 KiB.
Shared-process RSS includes normal history and allocator growth, not just
the second surface. [Actual pocket](everyday/pocket.png).

## Final Linux refinement pass

Root causes, repairs and the full scenario matrix are in
[frame pacing](performance.md). In short: the frame path did a division per
pixel and a fill call per sprite pixel, regenerated every sprite every frame,
scanned all processes per resident, and uploaded the whole window each frame;
the ambient rate was a fixed floor rather than a measured loop. All five are
fixed, residents now ease into and out of a walk, and the rate follows the
application's own CPU share instead of a constant.

Ambient scenarios hold 1.33–2.13% of one core at 4–8 fps with 0.64–0.80 ms
frames; interactions run at 29.7 fps for a bounded burst (4.2–4.4%); headless
stays at 1.60% and 9,068 KiB. The mascot gained deterministic lines for
returns, waking, the frame guard and unavailable capabilities, none of which
state a number the observation does not back.

## Village refinement pass

**Matched 90-second X11 runs:** 1.95% → 1.73% of one CPU, 19.46 → 19.71 MiB median RSS. The adaptive guard was at 4 FPS, not 30. Input-to-XDamage p50/p95 changed from 200.09/200.66 to 2.03/2.38 ms in a separate 4 FPS test. Headless RSS 7.78 MiB; rest CPU 0.40% with five-second intervals confirmed. The 10k synthetic grouping and storage tests got slower; see [measurements](reproduce.md). No 24-hour run.

This is an incremental update to `feature/habitat` at `24694b8`, not a new engine. The existing village, mountains, river, buildings and sprite artwork remain. Four destinations now cover Village, Residents, Petdex and Journal. Settings, shortcuts and raw diagnostics are contextual. The six-pixel-wide regular font is original; headings and the active destination retain the older bold glyphs. Profiles separate common readings from technical details. Favorite families get an accessory. Houses filter by habitat; group badges open exact membership.

Local-time activity comes from typed evidence, not rephrased logs. The feed holds at most 150 stories and reloads up to 30 observations / 5,000 process rows. A short-name burst isn't evidence of ancestry. Legacy observations retain raw strings, with no invented structured events. Journals use local calendar boundaries at recording time; legacy day totals remain UTC. Existing v1 configs work. The tested v1→v2 transaction preserves favorites, observations and day records; back up first because older binaries do not read the new schema.

**Verification:** 98 all-feature unit tests and two CLI integrations, 56 minimal unit tests and two integrations. Checks include simulated stale/absent values, worker faults and recovery, bounded queues, typed event evidence, daylight-saving tests, migration rollback, 10k identities, classification, favorite/variant retention, replay and narrow panels. Also migrated a real two-frame archive from the baseline binary: both original JSON exports matched after adding a new frame; SQLite reported schema 2 and integrity `ok`.

**Cloud GUI:** Xvfb 1280×720 plus 903×575 and 450×285, XDamage interaction timing, keyboard/mouse, repeated panel switching, compact restore and native Weston commits without DISPLAY. A real isolated X11 walkthrough was recorded. These aren't hardware tests. Fractional display behavior, actual audio and GPU drivers still need physical verification. Physical GPU presentation could not be benchmarked here; retaining softbuffer avoids an unproven dependency and allocation tradeoff.

Commits: `a22fcd8` elapsed replay; `ee39084` CI caches; `765b36d` integrated typed activity, local migration, recovery, typography and animation; `15354bb` GUI measurements; `a77595e` aggregation, narrow UI, lookup limits and regression tests. Remote status is tracked separately by the [Linux workflow](ci.md), not inferred from local checks.

## Implementation and verification

| # | Capability | Status | Evidence or boundary |
|---|---|---|---|
|1|Live Linux collection|Implemented and verified|Real procfs, controlled child, races, start-tick reuse, non-UTF8 and counter tests. Short-name changes, not exact exec tracing.|
|2|Animated ecosystem|Implemented and verified|Software pixels and timed poses under X11 and Wayland.|
|3|Six original species|Implemented and verified|Six base residents plus mascot, zombie and farewell art; deterministic art tests.|
|4|Arrivals and exits|Implemented and verified|Finite transitions, grouped farewells and parent arrival tests. Only observed changes count.|
|5|Inspector|Implemented and verified|Profile and details, human-readable metrics and family navigation. Live CPU strip; historical CPU trail up to 20 samples stopping at gaps.|
|6|Health weather|Implemented but not fully verified|Fixture PSI hysteresis and live load proxy. Actual PSI and thermal weather unavailable here; no temperature provider.|
|7|Family trees|Implemented and verified|Iterative hierarchy, cycles, reparenting, child/parent navigation, descendant filter, replay data.|
|8|Search and filters|Implemented and verified|Typed name/PID lookup, tree, fold, CPU/RSS sorting and species filter.|
|9|Persistent Petdex|Implemented and verified|SQLite favorites, times, counts, distinct built-in style keys, three independent achievements. No retrospective variant inference from v1.|
|10|Replay|Implemented and verified|Seeks reconstruct selected observations. Playback follows Unix second differences with speed scaling and a 100 ms minimum. Discontinuities over 30 seconds or backwards pause; marked gaps pause at the new observation. No interpolation.|
|11|Desktop overlay|Partially implemented|Same-window compact mode, pin, restore, click and optional WM floating hint. No independent simultaneous overlay, layer-shell or absolute position controls.|
|12|GPU attribution|Partially implemented|DRM engine deltas and optional NVML memory/context lists. Synthetic tests and driver absence verified. No per-process SM percentages or physical GPU tests.|
|13|Offline marketplace|Implemented and verified|Local preview and activation, CLI install/remove/export and rejection tests. Single-file format only.|
|14|Crowd grouping|Implemented and verified|36 live representatives plus at most 32 spirits; verified 10k identities, clicked a 194-member group.|
|15|Daily journal|Implemented and verified|Local and UTC summary links; 23/25-hour day, midnight, expiry and restart tests. Restart to refresh a changed system time zone.|
|16|Anomalies|Implemented but not fully verified|Bounded CPU, growth, I/O and churn rules; synthetic thresholds, no long-term false-positive study.|
|17|Variations|Implemented and verified|Seeded colors, silhouettes and poses. Not guaranteed identical after process restart.|
|18|Custom species/TOML|Implemented and verified|Inline palettes, timed frames and matching rules. Skins don't replace kernel identity or base classification.|
|19|Ambient audio|Implemented but not fully verified|Original pad, rain and cue; ALSA null and missing-device tests. Listening quality unverified.|
|20|Low power|Implemented and verified|Three-second minimum interval and reduced effects; measured.|
|21|Adaptive rendering|Implemented and verified|Event-driven frame cap and CPU hysteresis; measured 4 FPS guard. No separate fixed-step physics loop.|
|22|Hidden rendering|Implemented but not fully verified|Occlusion callback and manual H rest. Rest measured; backend automatic visibility signals not verified on every desktop.|
|23|Headless|Implemented and verified|No-default build without display, bounded JSON Lines and no-history tests.|
|24|Performance inspector|Implemented and verified|Real self CPU/RSS/PSS, collection and frame durations, queue, storage, visible count. Additional capability checks via doctor.|
|25|Accessibility|Partially implemented|Reduced motion, keyboard navigation, pixel scale and textual CLI. No accessibility tree, non-ASCII glyph coverage, or comprehensive fractional-DPI verification.|
|26|Wayland and X11|Implemented and verified|Native Weston session with DISPLAY removed, Xvfb, desktop interaction, resize and exit. Hardware and other WMs unverified.|
|27|Offline operation|Implemented and verified|Local runtime paths, no service or account. Not a packet-capture audit.|
|28|Capability inspector|Implemented and verified|Preferences lists collector, executable identity, display backend, GPU provider, pressure, temperature, battery, audio, notification and storage state with detected/degraded/unavailable/unsupported/unverified wording. `doctor --report` prints the same list with no process names, paths, command lines or user names.|
|29|Soak and failure injection|Implemented and verified in cloud|Fixed 15-minute, 1-hour, 6-hour and 24-hour ladders. Bounded CSV plus summary, harness-owned churn, replay and pocket navigation, synthetic ordinal-only frames in its own archive, clean-shutdown check. Only the 15-minute rung was executed here; the longer rungs are reproducible commands, not results.|
|30|Hardware qualification harness|Implemented, needs physical hardware|Non-root comparison against `/proc`, sysfs, pressure, diskstats and smaps, plus optional reference tools and one bounded GPU workload. Absent capabilities report skipped rather than passed. Executed only on hardware-free cloud guests.|
|32|Living village|Implemented and verified in cloud|Deterministic per-resident personalities, nine cosmetic routines shaped by the current observation, staggered decisions, waypoint movement on the existing walkable points, facial expressions, and bounded petting, treats, ball and bell interactions. Inspections stay the default; replay never invents care. Evidence: `scripts/village.py` stills and clip.|
|33|Personalization and social model|Deliberately deferred|Nicknames, accessories and richer creature-to-creature interaction need an application-family key and a separate persistence decision; the bell gathering is the only social behaviour for now.|
|31|Configuration locking|Implemented and verified|Advisory lock beside `config.toml`, revision re-read under the lock, atomic replace with directory sync. External editors do not participate, which is documented.|

## Engineering review

One package separates the kernel collector, identity model, simulation and SQLite from optional window/audio modules. Shared immutable observations move via a latest-value mailbox and six-job storage channel, with bounded replies. The archive can shed samples rather than block the window. Each write is a compressed observation, not a render frame. If recording fails, live sampling continues; if enumeration fails the GUI marks the retained view stale. [Workers](workers.md) back off on failed scans and allow up to three unwind resets. Worker shutdown has a two-second GUI deadline. Headless recording is synchronous; a slow disk can stretch intervals. No OOM recovery guarantee.

No process control, unsafe first-party Rust, shell telemetry, argv capture, archive extraction or executable pack content. Data uses private XDG paths. See [risk and retention](history.md) and [pack checks](packs.md). Treat your own database directory, dynamic libraries and login as trusted. Exports and JSON streams may identify users. No public release or registry submission.

**Dependency review.** Seven direct core dependencies: rustix, serde, serde_json, toml, rusqlite, flate2 and newly added jiff 0.2 (system timezone/zoneinfo without a bundled global database). winit/softbuffer avoid a GPU and web runtime. Optional ALSA and NVML wrappers isolate native driver boundaries. Unsafe code may exist inside dependencies. `cargo tree -d` shows parallel rustix/linux-raw-sys, syn and winnow versions from transitive requirements. Linux all-feature metadata reviewed 118 package license declarations. Cargo audit scanned 224 locked dependencies with no advisories returned. This does not certify system SQLite or drivers.

**Local quality gates:** formatting, strict all-target Clippy, GUI-only check, release build, docs, audit and license gate. Exercised both display paths, stress-switched panels and replay, and examined real screenshots. `scripts/install.sh` was run for install, in-place upgrade and uninstall against a staged prefix; archives from the previous head were re-opened, summarised and replayed by `scripts/compatibility.py`.

**Fixed during review:** empty pocket selection, replay chrome intercepting creature clicks, stale seek index after journal navigation, marker clicks using transient list positions, crowded roof placement, idle disk sampling denominators, missing-device GPU cadence regression, clipping of self metrics at small sizes, and a stale archive index performance issue. Time limits precluded exhaustive fault injection, long-duration leak qualification, full accessibility, multi-machine comparisons and compositor-specific integrations. Performance numbers apply only to the documented runs, not guaranteed budgets.

Commits: `9ee17d5` design gates, `540be54` model and config, `7aa47a6` integrated core, `104c2b3` profiling fixes and art, `be6a590` NVML, navigation and offline QA. The packaging commit contains this report. Use `git log --oneline` for the final delivery head.
