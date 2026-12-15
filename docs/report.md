# mochida 0.1 • implementation report

The native executable is usable offline. This is **not** full parity with every requested feature. See [actual display capture](valley.png), [build and controls](../README.md) and [exact checks and measurements](reproduce.md).

## Implementation and verification

| # | Capability | Status | Evidence or boundary |
|---|---|---|---|
|1|Live Linux collection|Implemented and verified|Real procfs, controlled child, races, start-tick reuse, non-UTF8 and counter tests. Short-name changes, not exact exec tracing.|
|2|Animated ecosystem|Implemented and verified|Software pixels and timed poses under X11 and Wayland.|
|3|Six original species|Implemented and verified|Six base residents plus mascot, zombie and farewell art; deterministic art tests.|
|4|Arrivals and exits|Implemented and verified|Finite transitions, grouped farewells and parent arrival tests. Only observed changes count.|
|5|Inspector|Implemented and verified|Selected self by mouse, another process via search. Live CPU strip; historical inspection is one checkpoint at a time.|
|6|Health weather|Implemented but not fully verified|Fixture PSI hysteresis and live load proxy. Actual PSI and thermal weather unavailable here; no temperature provider.|
|7|Family trees|Implemented and verified|Iterative hierarchy, cycles, reparenting, child/parent navigation, descendant filter, replay data.|
|8|Search and filters|Implemented and verified|Typed name/PID lookup, tree, fold, CPU/RSS sorting and species filter.|
|9|Persistent Petdex|Partially implemented|SQLite favorites, times, counts, species and milestone display. No exhaustive variant ledger or independent achievement collection.|
|10|Replay|Implemented and verified|Restart/load, scrubbing, sample speed, event jumps, marked history; no interpolation of missing measurements. Playback is by sample, not wall time.|
|11|Desktop overlay|Partially implemented|Same-window compact mode, pin, restore, click and optional WM floating hint. No independent simultaneous overlay, layer-shell or absolute position controls.|
|12|GPU attribution|Partially implemented|DRM engine deltas and optional NVML memory/context lists. Synthetic tests and driver absence verified. No per-process SM percentages or physical GPU tests.|
|13|Offline marketplace|Implemented and verified|Local preview and activation, CLI install/remove/export and rejection tests. Single-file format only.|
|14|Crowd grouping|Implemented and verified|36 live representatives plus at most 32 spirits; verified 10k identities, clicked a 194-member group.|
|15|Daily journal|Implemented and verified|UTC summaries with links, expiry and restart tests. No local-time day boundaries.|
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

One package separates the kernel collector, identity model, simulation and SQLite from optional window/audio modules. Shared immutable observations move via a latest-only slot and six-job storage channel, with bounded replies. The archive can shed samples rather than block the window. Each write is a compressed observation, not a render frame. If recording fails, live sampling continues; if enumeration fails the GUI marks the retained view stale. Worker shutdown has a two-second GUI deadline. A dead worker is flagged, not automatically recreated. Headless recording is synchronous; a slow disk can stretch intervals. No OOM recovery guarantee.

No process control, unsafe first-party Rust, shell telemetry, argv capture, archive extraction or executable pack content. Data uses private XDG paths. See [risk and retention](history.md) and [pack checks](packs.md). Treat your own database directory, dynamic libraries and login as trusted. Exports and JSON streams may identify users. No public release or registry submission.

**Dependency review.** Six direct core dependencies: rustix, serde, serde_json, toml, rusqlite and flate2. winit/softbuffer avoid a GPU and web runtime; no KMS or heavyweight client decoration feature. Optional ALSA and NVML wrappers isolate native driver boundaries. Unsafe code may exist inside dependencies. `cargo tree -d` shows parallel rustix/linux-raw-sys, syn and winnow versions from transitive requirements. The Linux all-feature metadata check reviewed 116 package license declarations. RustSec flagged the initial SQLite bindings; updated rusqlite to 0.44 with fallible unsigned conversions. Final audit scanned 219 locked dependencies with no advisories returned. This does not certify system SQLite or drivers.

**Local results:** 53 all-feature unit tests + 2 CLI integrations, 37 no-default unit tests + 2 integrations; formatting, strict all-target Clippy, GUI-only check, release build, docs, audit, license gate. Exercised both display paths, stress-switched panels and replay, and examined real screenshots. CI workflow included; remote job results are separate from these local checks.

**Fixed during review:** empty pocket selection, replay chrome intercepting creature clicks, stale seek index after journal navigation, marker clicks using transient list positions, crowded roof placement, idle disk sampling denominators, missing-device GPU cadence regression, clipping of self metrics at small sizes, and a stale archive index performance issue. Time limits precluded exhaustive fault injection, long-duration leak qualification, full accessibility, multi-machine comparisons and compositor-specific integrations. Performance numbers apply only to the documented runs, not guaranteed budgets.

Commits: `9ee17d5` design gates, `540be54` model and config, `7aa47a6` integrated core, `104c2b3` profiling fixes and art, `be6a590` NVML, navigation and offline QA. The packaging commit contains this report. Use `git log --oneline` for the final delivery head.
