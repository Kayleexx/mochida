# mochida 0.1 • implementation report

The native executable is usable offline. This is **not** full parity with every requested feature. See [actual display capture](valley.png), [build and controls](../README.md) and [exact checks and measurements](reproduce.md).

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

## Engineering review

One package separates the kernel collector, identity model, simulation and SQLite from optional window/audio modules. Shared immutable observations move via a latest-value mailbox and six-job storage channel, with bounded replies. The archive can shed samples rather than block the window. Each write is a compressed observation, not a render frame. If recording fails, live sampling continues; if enumeration fails the GUI marks the retained view stale. [Workers](workers.md) back off on failed scans and allow up to three unwind resets. Worker shutdown has a two-second GUI deadline. Headless recording is synchronous; a slow disk can stretch intervals. No OOM recovery guarantee.

No process control, unsafe first-party Rust, shell telemetry, argv capture, archive extraction or executable pack content. Data uses private XDG paths. See [risk and retention](history.md) and [pack checks](packs.md). Treat your own database directory, dynamic libraries and login as trusted. Exports and JSON streams may identify users. No public release or registry submission.

**Dependency review.** Seven direct core dependencies: rustix, serde, serde_json, toml, rusqlite, flate2 and newly added jiff 0.2 (system timezone/zoneinfo without a bundled global database). winit/softbuffer avoid a GPU and web runtime. Optional ALSA and NVML wrappers isolate native driver boundaries. Unsafe code may exist inside dependencies. `cargo tree -d` shows parallel rustix/linux-raw-sys, syn and winnow versions from transitive requirements. Linux all-feature metadata reviewed 118 package license declarations. Cargo audit scanned 224 locked dependencies with no advisories returned. This does not certify system SQLite or drivers.

**Local quality gates:** formatting, strict all-target Clippy, GUI-only check, release build, docs, audit and license gate. Exercised both display paths, stress-switched panels and replay, and examined real screenshots.

**Fixed during review:** empty pocket selection, replay chrome intercepting creature clicks, stale seek index after journal navigation, marker clicks using transient list positions, crowded roof placement, idle disk sampling denominators, missing-device GPU cadence regression, clipping of self metrics at small sizes, and a stale archive index performance issue. Time limits precluded exhaustive fault injection, long-duration leak qualification, full accessibility, multi-machine comparisons and compositor-specific integrations. Performance numbers apply only to the documented runs, not guaranteed budgets.

Commits: `9ee17d5` design gates, `540be54` model and config, `7aa47a6` integrated core, `104c2b3` profiling fixes and art, `be6a590` NVML, navigation and offline QA. The packaging commit contains this report. Use `git log --oneline` for the final delivery head.
