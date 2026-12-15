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

Measured on a 4 vCPU Ubuntu 24.04 VM under Xvfb, 12 scenarios of 15 s each:

| scenario | CPU (one core) | memory |
| --- | ---: | ---: |
| idle village | 1.9% | 20.7 MiB |
| creatures moving | 2.0% | 21.6 MiB |
| interaction burst | 4.6% | 21.4 MiB |
| rest mode | 0.5% | 21.0 MiB |
| headless (no window) | 1.5% | 9.2 MiB |

Frames are 632–842 µs, input-to-present is about 20 ms while a key is held, and
a nine-minute churn run settles at 23.4–24.2 MiB with history enabled. Two
longer runs and the attribution behind those numbers are in
[performance](docs/performance.md).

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
and `scripts/matrix.py`, `scripts/soak.py` and `scripts/bloat.py` measure cost.
First-party code contains no `unsafe`, `unwrap`, `expect` or recoverable panics,
no fabricated values, and no procfs, storage or network work in a paint callback.

MIT licensed — see [LICENSE](LICENSE).
