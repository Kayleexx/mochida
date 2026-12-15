# Release readiness

Status categories used here: **fixed and verified**, **implemented and verified
in cloud**, **implemented but requires physical hardware**, **partially
supported**, **fundamental platform limitation**, **deliberately deferred**,
**unresolved defect**. Nothing in this document is claimed beyond the evidence
in the row; the [remaining-issues inventory](inventory.md) keeps the full
classification.

## 1. Original remaining-issues inventory

See [inventory](inventory.md): seven reproducible correctness defects, two
performance regressions, five missing features, ten unverified hardware
capabilities, five platform restrictions and six deliberate scope decisions.

## 2. Defects found in this pass, with root cause

| Defect | Root cause |
| --- | --- |
| Vanished procfs rows were reported as unreadable and delayed departure by three scans | `Scan::read` inserted every `observe` error into the retention set, so `ENOENT` (only possible when the entry is gone) travelled the unreadable path |
| Two writers could both pass the configuration revision check | The check and the rename were not serialised, so a cooperating instance could overwrite newer preferences |
| `V` could not change replay speed while a resident was selected | The lifetime-watch binding was evaluated before the playback binding and did not exclude history |
| The documented watch re-arm did not exist | Documentation described a streak-based re-arm while the gate only cleared below 80% of the threshold |
| Resident memory grew ~5 MiB during recording | SQLite's 8 MiB default page cache filled with the growing archive, and each recorded frame allocated a fresh ~1 MB JSON buffer |
| User-local desktop entries were ignored | The resolver only scanned `<prefix>/usr/share/applications` |

## 3. Implemented fixes

* `ENOENT` is a departure in the same scan; `EACCES` and malformed records keep
  the three-scan retention. A test-only error override exercises the restricted
  path without depending on file permissions.
* Preferences are written under an advisory `flock` beside the file with a
  bounded 1 s wait, the revision is re-read inside the lock, and the atomic
  replace plus directory sync is unchanged.
* `V` means playback speed whenever the view is historical.
* The hysteresis band is documented and pinned by a test.
* The page cache is bounded to 1 MiB and the JSON, gzip and decode buffers are
  reused per archive.
* Desktop entries are read from `<prefix>/usr/share/applications`, then
  `$XDG_DATA_HOME/applications` (or `$HOME/.local/share/applications`), then up
  to four `$XDG_DATA_DIRS` entries, eight directories maximum, 512 entries,
  16 KiB per file, no symlinks. Entries from user directories are marked
  **inferred** (`verified: false`, "User desktop entry + executable"); only
  system entries stay verified.
* A capability inspector lists collector, identity, display, GPU, pressure,
  temperature, battery, audio, notification and storage state in Preferences,
  and `mochida doctor --report` prints the same list with no process names,
  paths, command lines, machine identifiers or user names.
* Two reproducible harnesses: `scripts/soak.py` (15 min / 1 h / 6 h / 24 h
  ladders) and `scripts/qualify.py` (non-root hardware comparison), plus
  `scripts/matched.py` for interleaved A/B runs and `scripts/install.sh` for
  clean install, upgrade and uninstall.

## 4. Regression-test evidence

Five earlier review repairs keep their tests. New tests:

| Test | Proves |
| --- | --- |
| `vanished_record_is_a_departure_not_an_unreadable_record` | deletion between scans is one `no longer observed`, no diagnostic, no stale row |
| `unreadable_pid_keeps_only_scoped_family_evidence_until_disappearance` | `EACCES` still retains for three scans without family proof |
| `concurrent_saves_serialize_and_never_overwrite_newer_preferences` | 8 racing writers, exactly one winner; without the lock every run had several |
| `past_profile_uses_its_own_observation_and_cannot_watch` | replay speed changes and no watch is created |
| `cpu_hysteresis_band_documents_when_a_condition_can_repeat` | 85% of the threshold stays quiet, 60% re-arms |
| `user_local_desktop_entries_are_inferred_not_verified` | user and AppImage entries match, system entries stay verified |
| `capability::tests::states_separate_detection_from_verification` | a device without utilisation is degraded, not available |
| `capability::tests::report_stays_free_of_process_detail` | the exported report contains no process names |

## 5. Benchmark distributions

Matched 60-second GUI runs, five per build, interleaved, same display (:99,
1280x720), same ~300-process population, default features, recording on:

| build | CPU median | CPU min | CPU max | spread | RSS median | RSS min | RSS max | PSS median |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| final | 2.03% | 1.95% | 2.18% | 0.23 pp | 22238 KiB | 22120 | 22392 | 17288 KiB |
| repaired d21db10 | 2.05% | 1.90% | 2.13% | 0.23 pp | 22200 KiB | 22178 | 22372 | 17307 KiB |
| original PR head 80d380b | 1.93% | 1.75% | 2.00% | 0.25 pp | 22268 KiB | 22050 | 22470 | 17357 KiB |
| previous main 9b8409b | 1.88% | 1.73% | 2.10% | 0.37 pp | 20286 KiB | 20178 | 20306 | 15337 KiB |

The final build sits 0.02 pp above the repaired head and 0.10 pp above the
original PR head, with a 0.23 pp spread across five runs. Read honestly, that
means the GUI target of 2.0% is **at the boundary, not clearly met**, and the
final build is not distinguishable from the repaired head: the difference
between the oldest and newest head is smaller than the run-to-run spread. The
remaining cost is not waste the sampler can drop. A thread breakdown of the same
run attributes 1.3 pp to the procfs worker, of which roughly 90% is open, read
and close on the per-process stat record at the configured one-second interval.
Sampling slower would meet the number by removing function, which this pass
refuses to do.

## 6. Before and after CPU and memory

* GUI, 15-minute soak with the final build: median **2.00%** of one core,
  maximum 3.80%, resident 21,056 → 24,788 KiB with the last twelve minutes flat
  (24,708 → 24,788 KiB), proportional set median 19,580 KiB, archive 903
  frames, 0 recorded gaps, clean shutdown.
* The same 15-minute soak on the pre-fix build reached 26,856 KiB and was still
  climbing when the page cache and per-frame JSON buffer were unbounded.
* Frame pacing during the soak: 100-frame reports at p50 639–1,015 µs,
  p95 992–1,493 µs, 4.0–6.8 FPS, queue 0, dropped 0.
* Headless and rest profiles are in the matched table.

## 7. Replay and storage measurements

`mochida benchmark`, 10,000-process synthetic frame, five interleaved runs each,
p50 with minimum and maximum:

| metric | final | repaired d21db10 | previous main 9b8409b |
| --- | ---: | ---: | ---: |
| group + update | 0.144 ms (0.142–0.144) | 0.144 ms (0.143–0.155) | 0.798 ms (0.794–0.860) |
| tree | 0.359 ms (0.358–0.361) | 0.361 ms (0.360–0.395) | 0.363 ms (0.361–0.404) |
| store (compress and write) | 9.961 ms (9.176–10.688) | 10.130 ms (9.316–12.406) | 17.720 ms (17.207–20.658) |
| replay (fetch, inflate, parse, sanitise) | 7.074 ms (7.025–7.354) | 7.228 ms (7.106–8.167) | 6.847 ms (6.795–7.424) |
| summary over 300 recent frames | 72.766 ms (71.211–76.430) | 72.254 ms (71.795–84.574) | not measured |

Reusing the decode buffer and adding a fast path to `clean` recovered about 2%
of replay against the repaired head, but the repaired head remains ~3% above the
previous main: the cost is the additive per-process `app` field in the history
schema, which a boxed representation made slower (7.56 ms). That regression is
accepted and documented rather than hidden; it applies to 10,000-process
synthetic frames, while a live 300-process frame replays in 0.23 ms. Record cost
halved against main (17.7 → 9.96 ms) because the JSON and gzip buffers are
reused per commit, and grouping is 5.5× faster.

Archive behaviour at 15 minutes of live recording: 903 frames, 4.5 MB database,
0 recorded gaps, no WAL backlog (rollback journal mode), clean shutdown. Old
archives from the previous merged main were opened, summarised, appended to and
replayed with identical exported values (`scripts/compatibility.py`).

## 8. Memory stability

* GUI soak: warmup to 24.5 MiB within three minutes, then 80 KiB of change over
  the remaining twelve; no monotonic trend.
* Absolute resident memory is dominated by file-backed mappings (anonymous
  memory was 10.9 MiB of 24.5 MiB at fifteen minutes), so the anonymous number
  is the honest one for "heap growth".
* Bounded retention: page cache 1 MiB, decoded frame 16 MiB cap, timeline
  1,000,000 keys, recent identity cache 16,384 names, trail 24 samples.

## 9. Soak duration actually completed

Fifteen minutes (the `smoke` rung), on the final build, with churn every 20 s,
replay navigation every 45 s, pocket toggles every 2 minutes and two synthetic
ordinal-only frames injected into the harness's own archive. The 1-hour, 6-hour
and 24-hour rungs are reproducible commands, **not executed** here:

```sh
xvfb-run -a python3 scripts/soak.py --profile stability
xvfb-run -a python3 scripts/soak.py --profile long
xvfb-run -a python3 scripts/soak.py --profile release
```

## 10. Hardware qualification results

`scripts/qualify.py` runs on this guest but almost every hardware group is
`skipped`: no `/dev/dri`, no ALSA card, no battery, no thermal zone, no PSI, no
notification client. Process enumeration, per-process RSS, start ticks, CPU
scope, network and storage counters were compared against independent kernel
interfaces and passed. No GPU, battery, temperature, audio-quality,
notification-delivery, fractional-scaling or compositor-specific result is
claimed; each is listed as requiring physical hardware with its own command.

## 11. Accessibility and display compatibility

Keyboard operation, reduced motion, integer scaling, dense rows, frozen views
and text search work and are covered by GUI tests and screenshots. The renderer
is a 6×8 ASCII bitmap font: non-ASCII names display `?` while the original text
is preserved for search and clipboard. No accessibility tree, no full IME and
no verified fractional scaling; those remain partially supported and are
listed as such.

## 12. Remaining unsupported capabilities

Per-process SM utilisation and MIG breakdown, cgroup/session resource view,
comment-preserving configuration edits, AppImage/Flatpak/snap provenance beyond
desktop and scope evidence, always-on-top and positioning on Wayland, and
screen-reader support. See the [inventory](inventory.md) for the reasons.

## 13. Packaging verification

`bash scripts/package.sh` produced a 2.9 MB tarball with the binary, desktop
entry, icon, licence, documentation and packs and self-verified the desktop
entry and a headless run. `bash scripts/install.sh --destdir ...` installed,
reinstalled over itself and uninstalled cleanly while leaving user data alone.
An archive written by the previous merged main opened, summarised, appended to
and replayed without loss. `packaging/PKGBUILD` is provided for local review;
nothing was published to the AUR, a distribution repository or GitHub Releases.

## 14. Local and remote CI

Local: formatting, strict all-target Clippy with and without features, the full
unit and integration suite for all features and for `--no-default-features`,
GUI-only check, rustdoc, license gate (118 declarations), `cargo audit` (1,650
advisories, 224 dependencies, no matches), packaging smoke test, accuracy and
scope harnesses, native X11 verification, nested Weston verification, archive
compatibility and the soak above.

Remote CI is whatever the pull request reports; local results are never claimed
as remote results.

## 15. Commit identifiers

Hardening pass (this pull request):

* `14c40e2` departure semantics, bounded resident memory, capability and
  qualification tooling, packaging and readiness documents
* `f710587` soak keystroke containment, metadata provenance, capability frame
  and qualification-report privacy
* `ccc6661` focused-window guard for the soak harness

The living-village pass is a separate branch and pull request stacked on this
head.
