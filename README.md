# mochida

**your computer, as a village.**

mochida shows what your machine is doing as a small pixel village: every running
application is a creature, and how it behaves follows what the process is
actually doing. It only ever reads — nothing here signals, renames or stops a
process.

![the village at noon](docs/valley-day.png)

A minute of the village in motion, with its sound: [mochida-showcase.mp4](docs/mochida-showcase.mp4).
The full tour — every screen, the care interactions, settings, health and history —
is [mochida-walkthrough.mp4](docs/mochida-walkthrough.mp4).

![creatures walking and being petted](docs/village.gif)

## what it does

- **a village instead of a table.** processes are creatures in a meadow, mill,
  pond and tunnels; CPU, memory, age and parentage decide how they move and rest.
- **honest numbers.** a tree, resident profiles and a replay timeline with the
  same evidence as the village view. `--` means a value is not available and `?`
  means it is not verified; nothing is invented.
- **history you can rewind.** samples are archived locally in SQLite, so you can
  scrub back through an incident and see what the machine looked like.
- **watches.** rules on CPU, memory or family can raise a local notification.
- **cosmetic care.** pet a creature, drop a treat, roll the ball, ring the bell.
  no currency, no streaks, no penalty; ignoring it changes nothing.
- **quiet.** a low-power mode, reduced motion, an ambient CPU guard,
  zen mode (`.`) and a pocket window, all bounds-tested.

## install (linux, tested)

Arch:

```sh
sudo pacman -S --needed base-devel rust sqlite alsa-lib wayland libxkbcommon \
  libxkbcommon-x11 libx11 libxcb libxi libxcursor libxrandr
git clone https://github.com/Kayleexx/mochida && cd mochida
cargo build --release --locked
bash scripts/install.sh --prefix "$HOME/.local"
```

Debian/Ubuntu needs `build-essential pkg-config libsqlite3-dev libasound2-dev
libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev libxi-dev libxcursor-dev
libxrandr-dev` instead of the first line. Or install straight from the tree with
`cargo install --locked --path .`.

macOS and Windows are **not** supported yet: there is no collector for them, and
this project does not ship platforms it cannot test. The collector, identity
evidence and capability probes are Linux-only behind `cfg(target_os)`; a port
needs real process discovery, stable identities, grouping and measured budgets
before any support claim, and nothing here stands in for that.

## what it costs

Measured on the machine this was written for: an Arch desktop (Legion 5, Ryzen 7
260, Radeon 780M), native Wayland session, 1280x720 window, 488 system
processes, diagnostic tracing off.

| what | measured |
| --- | ---: |
| running cost, village open | 3.0% of one core |
| memory (RSS) | 31.1 MiB steady |
| window | 1280x720, scales cleanly on a HiDPI desktop |
| process scan | ~500 processes in 5–12 ms, once every two seconds |

Under the test harness (Xvfb, private config, 150–300 extra children) the
scenarios come out like this: idle village 2.4%, creatures moving 2.7%,
continuous interaction 4.4%, churn 4.1%, low power 1.2%, rest 0.5%, headless
1.8% of a core, memory 24–27 MiB, frames 620–740 µs at p50 with p95 ≤ 1.1 ms.
The three paces differ as intended: eco 4 fps, balanced 7–9 fps, smooth 16–18 fps
of ambient frames, with the full 30 fps while you interact.

[docs/performance.md](docs/performance.md) has the attribution, the
before-and-after numbers and the scaling table.

![residents, applications first](docs/residents.png)

![system health](docs/health.png)

## how it was checked

`scripts/audit.py` walks every screen and control of the running app — first
launch, careful play, residents modes, sorting, filtering, freezing, search,
row actions, watches, naming, lineage, departed residents, profile and technical
detail, Petdex, packs, achievements, journal, diary, resources, health,
preferences, watches, help, churn, restart — and photographs each stop, failing
when the app stops responding or a screen does not change. It runs on a private
display against harness-owned children and never touches the desktop session.

`scripts/record.sh OUT SECONDS` checks the other half: it records the village under
real process churn and compares every rendered frame. Each creature carries a
stable id and an explicit arriving / active / departing life, so the run fails if
any body appears away from the edge of the meadow, vanishes without walking out,
moves further than a walk, or settles on top of another. A 200-second churn run
draws about 65,000 body-frames. On the release revision it reports 57 problems in
200 seconds — 56 pairs of creatures standing on each other for about a second and
one creature that stopped walking out 393 ms into its exit — and nothing else:
no creature appears away from the edge, vanishes in the meadow or jumps. That
residue is a known open defect, not a pass, and it is stated here rather than
hidden.

## keys

`1`–`4` village, residents, petdex, journal · `?` field guide · `6` settings ·
`o` care popover · `n` name a family · `.` zen · `r` replay · `h` rest ·
`q` quit. The village pans with the arrows and zooms with `+`/`-`.

## performance

Everything measured lives in one place: [docs/performance.md](docs/performance.md)
— the root causes, the before-and-after present table, the twelve-scenario
matrix, the soak runs and the resident-memory attribution.

## contributing

Format, clippy and the test suite must pass; `scripts/gui.py`,
`scripts/village.py` and `scripts/frames.py` are the display harnesses CI runs,
`scripts/audit.py` walks every screen end to end, and `scripts/matrix.py`,
`scripts/soak.py` and `scripts/bloat.py` measure cost.
First-party code contains no `unsafe`, `unwrap`, `expect` or recoverable panics,
no fabricated values, and no procfs, storage or network work in a paint callback.

MIT licensed — see [LICENSE](LICENSE).
