# mochida

**your computer, as a village.**

mochida shows what your machine is doing as a small pixel village: every running
application is a creature, and how it behaves follows what the process is
actually doing. It only ever reads — nothing here signals, renames or stops a
process.

![the village at noon](docs/valley-day.png)

Mochida was built with Capy. I am a Capy Ambassador and receive Capy Max free.
[Read the build notes](docs/building-with-capy.md).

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

Mochida supports Linux with native Wayland and X11 windows, plus a headless mode.

The x86_64 tarball contains the executable and desktop files. On a minimal
Ubuntu 24.04 installation, install the runtime libraries before launching it:

```sh
sudo apt install libasound2t64 libsqlite3-0 libwayland-client0 libxkbcommon0 \
  libxkbcommon-x11-0 libx11-6 libx11-xcb1 libxi6 libxcursor1 libxrandr2 \
  libxcb-xfixes0
```

The default build loads NVIDIA's NVML library dynamically when present. NVIDIA
hardware and drivers are optional. The GPU row displays `--` when a device
reading is unavailable.

## performance and checks

The [performance notes](docs/performance.md) record release-build measurements,
workloads and the limits of the results. The Linux workflow tests the full
and minimal feature sets and drives both native Wayland and X11 windows.

`MOCHIDA_STRESS=1 cargo test --locked churn_never_breaks` exercises the
village under seeded process churn. `CAPTURE_FRAMES=0 bash scripts/record.sh
OUT SECONDS` checks the rendered frames under live churn.

![residents, applications first](docs/residents.png)

## command line

```sh
mochida --headless --samples 5   # live JSON Lines, no window
mochida status                   # what this machine can report (also: doctor)
mochida diagnose                 # plain-language reading of the current load
mochida benchmark                # collector timing
mochida config validate          # also: config defaults
mochida packs list               # also: install, activate, export, remove, reset
mochida history summary          # also: export PATH, clear --yes, reset-all --yes
```

`mochida --help` lists every option, including `--low-power`, `--no-history`,
`--reduced-motion`, `--no-audio` and `--companion`. Example content packs are in
[`packs/`](packs).

## sound

Sound starts off. Enable it in Settings with `6`, then `s`. Open Preferences
with `8` to adjust ambient and effect levels independently. The app synthesizes
wind, rain and care sounds locally.

## keys

- `1`–`4` open Village, Residents, Petdex and Journal.
- `?` opens keyboard help. `6` opens Settings and `8` opens Preferences.
- `o` opens care in the Village. `/` searches. `r` opens replay.
- `.` toggles zen mode, `h` toggles rest, and `q` quits.
- Use the arrow keys to pan and `+` or `-` to zoom.

MIT licensed. [License](LICENSE).
