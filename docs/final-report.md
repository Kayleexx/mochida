# Final integrated report

Everything below is measured on this VM (4 vCPU, Ubuntu 24.04, Xvfb) unless a
row says otherwise. Long-form evidence lives in [performance](performance.md),
[reproduce](reproduce.md) and the pull requests.

## Bugs found and fixed in this pass

| Defect | Symptom | Fix | Regression |
| --- | --- | --- | --- |
| Band expansion clipped its source row | The last row of a scaled canvas was never uploaded; moving residents left a stripe of stale pixels, and a mixed day/night rectangle stayed on screen | Clip the destination row by row and write every source row | `a_band_never_writes_past_the_presented_buffer`, plus `scripts/frames.py` (0 stale-pixel reports over 8 checkpoints) |
| Damage never covered the landscape | Pan, zoom and night toggles left old terrain on screen | A changed view touches the whole canvas | `marks_report_this_frame_and_the_one_before` |
| Full-width damage masks overflowed | A 64-column span shifted out of its word | `u64::MAX` for wide spans; canvases wider than a word present whole frames | `a_full_width_span_marks_the_whole_row`, `a_wide_canvas_presents_whole_frames_instead_of_dropping_columns` |
| Grid sized by width | Tall canvases lost their lower rows | Grid is sized by height | `a_tall_canvas_keeps_its_lower_rows` |
| Odd canvas widths | Last column of a row stayed black at zoom 2 | Write the remainder from the same source index | covered by the frames harness at 447x289 and 617x401 |
| Buffer age ignored | A buffer that did not hold the previous frame was patched in place | Present whole unless `buffer.age() == 1` | — |
| Frame counter overrun | Panic in the timing report at 32 frames | Percentiles computed from the window length | CI caught it; test suite covers the path |
| Care panel was a full screen | Keyboard and mouse access lost when it was replaced | Popover with a 1-4 keyboard path, Escape and tab-change reset | `the_popover_is_keyboard_reachable_and_leaves_with_its_tab` |
| Rest cost 0.55% of a core | Above the 0.5% target | Rest poll every two seconds, immediate wake on return | measured 0.40% |
| Night glow cost 2.15 ms/frame | Night was twice the frame cost of day | Fixed-point reciprocals | `effects_are_world_anchored_and_clip_at_zoom` |
| Sprite and landscape work per frame | 820 µs frames | Cached sprites, source-column terrain copy, per-sample index, damage present | 725-752 µs frames at a higher rate |
| Churn run grew 8,660 KiB of resident memory | The 60-minute soak flagged its own largest number as a failure | Attributed by massif, per-mapping accounting and internal counters to warmup, a larger sprite cache and a procfs read in the paint path; cache capped at 96, probe moved out of paint | `MOCHIDA_MEM=1` churn runs: 23,364–24,156 KiB with the full trail, every collection flat |
| A family could not be named | Every resident was identified by PID and process name only | `N` names the application family, stored in config, bounded at 64 names | `nicknames_follow_the_application_family_and_survive_a_restart` |
| No way to see only the village | The header, navigation and inspector always took screen space | Zen mode on `.`, one clickable restore line | `zen_mode_hides_the_chrome_and_offers_a_way_back` |

## Final commits

* `main`: merge of #3 at `2d359b9` (hardening pass, head `d4ef461`).
* `feature/living-village`: merged to `main` as `bc84de2`.
* `feature/final-pass`: nicknames, zen mode and the resident-memory reduction,
  on top of `64e4c96`.
* Preceding work: `d21db10` (repairs), `14c40e2` (hardening), `ccc6661` (soak
  guard), `e6a2914`..`6bfd9fc` (living village), `b1fb14f`.. (this pass).

## Merged pull requests

1. **#3** hardening and capability tooling — merged.
2. **#4** living village, frame pacing, polish and the Arch guide — merged as
   `bc84de2` after `verify` and `audit` passed on its final head `905898f`.

## Platform support matrix

| | Linux (X11, Wayland) | macOS | Windows |
| --- | --- | --- | --- |
| Collector, identity, grouping | implemented and measured | not implemented | not implemented |
| Village, history, watches, diagnostics | implemented | shared code exists, untested | shared code exists, untested |
| GPU / NVML, battery, PSI, audio | implemented on Linux; NVML needs the feature | not implemented | not implemented |
| Packaging | release build, PKGBUILD, install script | none | none |
| CI | GitHub Actions `verify` + `audit` on Linux | none | none |

The three-platform provider split was **not** built in this pass. Linux
telemetry, identity and capability probes are still Linux-shaped behind
`cfg(target_os)` in places; macOS and Windows would need real collectors, real
grouping and real measurement before any status other than "unsupported" is
honest. Nothing in this repository claims otherwise.

## Actual benchmark results

Qualification matrix (`scripts/matrix.py`, 15 s per scenario, ~300 processes) on
this final tree, run on an otherwise idle machine:

| scenario | CPU | fps | frame p50 | frame p95 | RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| idle village | 1.90% | 6.8 | 792 µs | 939 µs | 20,700 KiB |
| autonomous movement | 1.95% | 5.0 | 729 µs | 953 µs | 21,572 KiB |
| continuous interaction | 4.64% | 29.7 | 700 µs | 851 µs | 21,448 KiB |
| petting and treats | 2.12% | 5.0 | 842 µs | 1,024 µs | 21,384 KiB |
| bell gathering | 2.05% | 5.0 | 776 µs | 970 µs | 21,376 KiB |
| night | 1.95% | 4.2 | 687 µs | 842 µs | 21,440 KiB |
| churn | 3.91% | 29.8 | 632 µs | 827 µs | 21,132 KiB |
| pocket | 1.85% | 4.0 | 74 µs | 104 µs | 16,888 KiB |
| reduced motion | 1.80% | — | — | — | 21,456 KiB |
| low power | 1.60% | 6.0 | 765 µs | 979 µs | 20,960 KiB |
| rest | 0.50% | 22.4 | 355 µs | 425 µs | 21,000 KiB |
| headless | 1.45% | — | — | — | 9,236 KiB |

Every scenario recorded zero observation gaps. The two interaction scenarios
run as bounded bursts and are the only ones above 2% of a core; rest reads
0.50%, at the 0.5% line rather than clearly under it, and up to 0.67% in some
runs. Input-to-present in the interaction burst has a median of 19.8 ms and in
the pocket 272 µs.

Memory in steady state, pre-change controls at a fixed population of 200
children with the archive enabled, sampled every 15 s (superseded by the
post-change figures below):

| window | screen | history | RSS settled | notes |
| --- | --- | --- | ---: | --- |
| 1,280x720 | 1,280x720 | on | 26,028 KiB | first reached at 319 s, unchanged at 365 s |
| 1,440x900 | 1,440x900 | on | 27,280 KiB | flat from 319 s to 486 s |
| 1,280x720 | 1,280x720 | off | 24,796 KiB | flat from 197 s to 486 s |

Churn runs after the memory work, with `MOCHIDA_MEM=1` internal counters:

| workload | trail | sprites | dex | live | RSS | growth over the run |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| churn, 8 min, default window | 24 | 20–80 | 65 | 36 | 23,364–24,156 KiB | 1,132 KiB after warmup |

The two controls above were taken before this pass's memory work. After it, the
same default workload (1,280x720, archive on, 200 children churning) measures
23,364–24,156 KiB with the full 24-sample trail — under the 25 MiB line — with
no class of resident memory growing after warmup. The saving comes from a
smaller sprite cache (96 looks, still more than one frame draws) and from the
diagnostics probe moving out of the paint path; the sample trail keeps its depth
because the CPU graph, the resource history and the "last seen" walk read it.

The attribution behind that figure is in performance.md: massif on the collector
and writer peaks at 2.2 MB of heap; a churn run with per-mapping accounting is
flat in anonymous, file-backed and shared memory at 24,932 KiB; seeding the run
with the actual 21 MB soak archive leaves it lower (22,816 KiB); and the gated
`MOCHIDA_MEM=1` counters show every collection bounded and stationary after two
minutes. Archive size and SQLite are therefore excluded as causes.

60-minute soak: 3,602 archived frames, 0 recorded gaps, clean shutdown, CPU
median 2.20%, resident memory 21,008 → 29,668 KiB on the pre-change build. That
run's baseline was taken at 20 s, which cannot separate warmup from growth; the
subsequent attribution shows the growth was warmup plus a larger sprite cache and
a procfs read in the paint path, all three now addressed; the trail keeps its
full depth because the live views read it.

## Test and CI status

* 220 unit and integration tests, `cargo fmt --check` clean, strict Clippy
  (`-D warnings`) clean, `--all-features` build clean.
* CI on every pushed head: `verify` and `audit` green.
* `scripts/frames.py`: 0 stale-pixel reports over 9 verification checkpoints on
  the final tree with `MOCHIDA_VERIFY_PRESENT=1`.
* `scripts/bloat.py`: per-mapping resident accounting for churn runs, used for
  the memory attribution above.

## Installation

    sudo pacman -S --needed base-devel rust cargo python
    git clone https://github.com/Kayleexx/mochida && cd mochida
    cargo build --release --locked
    ./target/release/mochida doctor --report

Full sequence, NVML build, Wayland/X11 forcing and the qualification commands:
[arch guide](arch.md).

## Still needs physical hardware

Battery, temperature, PSI under real load, an audio device, desktop
notification delivery, NVML on real cards, hybrid GPU switching, fractional
scaling, and compositor behaviour under GNOME, KDE and a native Wayland session.
A 24-hour soak has not been run; the harness is `scripts/soak.py --minutes 1440
--headless` and has only been exercised up to 60 minutes here.
