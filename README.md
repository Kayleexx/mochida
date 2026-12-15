# mochida

**your computer, as a village.**

mochida shows what your machine is doing as a small pixel village: every running
application is a creature, and how it behaves follows what the process is
actually doing. It only ever reads — nothing here signals, renames or stops a
process.

![the village at noon](docs/valley-day.png)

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

Measured on a real Arch desktop (Ryzen 7 260, Radeon 780M, 1280x720 window)
with about 500 system processes plus 150–300 harness children, twenty seconds
per scenario, under Xvfb with private config directories:

| scenario | CPU (one core) | memory | presented |
| --- | ---: | ---: | ---: |
| idle village | 8.8% | 24.7 MiB | 8.9 fps |
| creatures moving | 9.2% | 25.4 MiB | 9.0 fps |
| continuous interaction | 11.6% | 27.2 MiB | 29.8 fps |
| churn | 11.8% | 25.5 MiB | 29.9 fps |
| low power | 4.3% | 23.1 MiB | 6.0 fps |
| rest | 2.2% | 23.6 MiB | 24.8 fps |
| headless (no window) | 9.8% | 10.8 MiB | — |

Frames cost 595–722 µs at p50 (p95 ≤ 952 µs) with no observation gaps. The three
animation paces differ as intended: eco 4 fps, balanced 9 fps, smooth 16 fps of
ambient frames, with the full 30 fps while you interact.

The old 2% / 25 MiB budgets were measured on a 4 vCPU cloud VM with a few hundred
processes. On a busy desktop they are not met, and the extra cost is the
per-process sampler, not drawing: the same machine samples ~500 processes every
two seconds. Rather than redefine the budget, the number is reported as it is.
[performance](docs/performance.md) holds the attribution, the present-table
comparison and the soak runs.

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
