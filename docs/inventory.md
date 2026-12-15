# Remaining-issues inventory

Every item below is classified once, with the evidence that decides it. The
classes are:

1. Reproducible correctness defect
2. Performance regression
3. Missing functionality
4. Unverified hardware-dependent capability
5. Fundamental platform restriction
6. Deliberate product-scope decision

A missing physical-hardware test is class 4, never class 1. A behaviour the
kernel or a compositor forbids is class 5, never class 3.

## 1. Reproducible correctness defects

| Item | Evidence | Status | Regression test |
| --- | --- | --- | --- |
| A vanished `/proc/PID/stat` row was reported as an unreadable record, delaying departure by three scans and writing an "unobservable" diagnostic | Synthetic procfs: delete `60/stat` between scans. Before: `unobservable 60:1` plus `Missing{restricted:false}` in the same sample, departure three scans later. After: `no longer observed 60:1` in that sample, no diagnostic, no stale row | Fixed and verified | `vanished_record_is_a_departure_not_an_unreadable_record` |
| Restricted records conflated with missing ones by the old fixtures | The retention path is now driven by an explicit `PermissionDenied` fixture instead of a deleted file | Fixed and verified | `unreadable_pid_keeps_only_scoped_family_evidence_until_disappearance` |
| Two instances (or a save racing an external edit) could both pass the revision check and silently overwrite the newer preferences | 8 threads with a barrier saving the same baseline revision: without the lock 6/6 runs produced several winners; with the advisory lock exactly one wins | Fixed and verified | `concurrent_saves_serialize_and_never_overwrite_newer_preferences` |
| `V` in replay was captured by the lifetime-watch binding whenever a resident was selected, so the documented 1×/2×/4× control was unreachable while inspecting the past | Key sequence in replay with a selection: speed stayed 1 and the notice said "Return to live before editing watches" | Fixed and verified | `past_profile_uses_its_own_observation_and_cannot_watch` |
| Documented watch re-arm ("a new streak during cooldown is reported when cooldown ends") did not match the implemented 80% hysteresis band | Long streak trace: drop to 85% of the threshold keeps the condition quiet; clearing 72% re-arms at once | Documentation corrected, behaviour pinned | `cpu_hysteresis_band_documents_when_a_condition_can_repeat` |
| Resident memory climbed ~5.6 MiB over 15 minutes of GUI recording | `smaps_rollup` over a live soak: anonymous grew while the SQLite cache filled toward its 8 MiB default, and a fresh 1 MB JSON buffer was allocated per recorded frame | Fixed and verified in cloud (bounded 1 MiB cache, reused decode/encode buffers) | soak trend in [reproduce](reproduce.md); history tests unchanged |
| User-local desktop entries were never read, so user installations stayed unidentified | `$XDG_DATA_HOME/applications` fixture with a desktop file was ignored; now attributed and marked inferred | Fixed and verified | `user_local_desktop_entries_are_inferred_not_verified` |

The five earlier review failures (row identity binding, scoped coverage,
recording continuity, audio propagation, volume preference application) keep
their original regression tests and semantics.

## 2. Performance regressions

| Item | Evidence | Status |
| --- | --- | --- |
| 10,000-process synthetic replay went from 7.00 ms to 7.34 ms p50 (+5.7%) | Interleaved `benchmark` runs: the delta is the added per-process `Proc.app` field in the additive history schema (+0.25 ms deserialise, +0.08 ms sanitise) | Accepted and documented; boxed variant measured slower (7.56 ms). Live frames (300 processes) replay in 0.23 ms |
| `summary()` costs 79 ms at 10,000 processes, 6 ms at 300 | It decodes up to 16 MiB of frames per request on the history worker | Bounded and off the render loop; not optimised further, because the work is the honest decode of recorded frames |

## 3. Missing functionality

| Item | Why it is missing | Status |
| --- | --- | --- |
| Per-process SM utilisation and MIG breakdown | NVML does not expose it | Deliberately deferred |
| Cgroup or session resource view | Accurate limits are obtainable, but mixing host-wide and cgroup counters needs a new scope model | Deliberately deferred |
| Accessibility tree, full IME, non-ASCII glyph coverage | Needs a native a11y bridge and a Unicode font, both disproportionate for the pixel renderer | Partially supported: keyboard operation, reduced motion, integer scaling, ASCII fallback `?`, Unicode search and clipboard of the original text |
| Comment-preserving configuration edits | Needs a TOML round-trip editor | Deliberately deferred; documented, with an explicit Save/Confirm step |
| AppImage, Flatpak and snap provenance beyond Desktop-entry evidence | Requires parsing container metadata and AppImage headers | Partially supported: user-local desktop entries, Flatpak and scope evidence are used; nothing is executed |

## 4. Unverified hardware-dependent capabilities

| Capability | Why unverified | How to verify |
| --- | --- | --- |
| NVML utilisation, memory and contexts | No NVIDIA GPU in the cloud guest | `python3 scripts/qualify.py --groups gpu --gpu-workload` on a host with a driver |
| AMD/Intel DRM fdinfo counters | No `/dev/dri` in the guest | `qualify.py --groups gpu` with a compositor running |
| Temperatures | No hwmon or thermal zone exposed | `qualify.py --groups temperature` |
| Battery, charging and AC transitions | No battery | `qualify.py --groups power`, then unplug the charger |
| Pressure stalls (PSI) | Kernel built without `/proc/pressure` | `qualify.py --groups pressure` |
| Audio output quality | No ALSA device; only null and missing-device paths are tested | `qualify.py --groups audio` plus a listening check |
| Desktop notification delivery | No session bus or `notify-send` | `qualify.py --groups notification --notify` |
| Fractional scaling, 125–200%, hotplug | Xvfb has no scaling model | `qualify.py --groups display` plus the manual checklist in a real session |
| KDE, GNOME, Hyprland, Sway behaviour | Only Weston (nested) and Xvfb were available | `scripts/wayland.py` on each compositor |
| Suspend and resume | The guest cannot change power state | `qualify.py --soak-minutes 15` across a manual suspend |

## 5. Fundamental platform restrictions

| Restriction | Consequence |
| --- | --- |
| procfs reads are not atomic per process | A scan can see a state change mid-read; the collector treats a vanished row as departure and an unreadable one as unresolved |
| Wayland forbids global positioning and click-through | Pocket mode is an ordinary toplevel; always-on-top depends on the compositor |
| Compositors own occlusion signals | Rest mode has an explicit `H` fallback |
| PID namespaces and `hidepid` | Processes outside the namespace or hidden by permissions cannot be measured; they are reported as unreadable, not absent |
| The renderer uses a 6×8 ASCII font | Glyphs outside it show `?`; the underlying identity is preserved for search and clipboard |

## 6. Deliberate product-scope decisions

| Decision | Rationale |
| --- | --- |
| Process management stays read-only | Safe identification for display does not establish safe signalling |
| No network access, accounts or remote assets | Offline, auditable behaviour |
| Four destinations and hand-made pixel art | Product identity |
| No argv or environment inspection | Privacy; identity comes from executable links, cgroups and bounded desktop metadata |
| Single-file sprite packs that cannot execute code | Local marketplace without a sandbox escape |
| Notifications off by default, generic text, 30 s rate limit | Optional and quiet |
