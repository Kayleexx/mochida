# mochida

**your computer is alive.** A read-only Linux process monitor inside a tiny spring valley. Find a compiler in the workshop, follow a process back to its parent, or rewind to a recorded pressure event. No account, web runtime, remote assets or network service.

![The running village under X11](docs/valley.png)

## Build & run

Tested on x86-64 Ubuntu 24.04 with Rust 1.100.1. Use stable Rust with Cargo. For the full build, Debian/Ubuntu users need `build-essential pkg-config libsqlite3-dev libasound2-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev libxi-dev libxcursor-dev libxrandr-dev`. On Arch, use `base-devel rust sqlite alsa-lib wayland libxkbcommon libxkbcommon-x11 libx11 libxcb libxi libxcursor libxrandr` (or use rustup instead of distro Rust).

```sh
cargo build --workspace --release --locked
./target/release/mochida
./target/release/mochida --reduced-motion --low-power --no-history
./target/release/mochida doctor
./target/release/mochida --headless --no-history --samples 3
```

The build needs the locked dependencies cached or accessible; the **application** works offline. For a display-free binary use `cargo build --release --locked --no-default-features`. It defaults to JSON Lines. For a GUI without ALSA add `--features gui` to that build. Optional `--features nvml` is for NVIDIA hosts sharing the driver's PID namespace; read [GPU notes](docs/gpu.md) first. Run as your own user.

Install from source with `cargo install --locked --path .`. For desktop integration, install `desktop-file-utils`, then:

```sh
bash scripts/package.sh
mkdir -p "$HOME/.local"
tar -C "$HOME/.local" -xzf "target/mochida-$(uname -m)-linux.tar.gz"
```

Ensure `~/.local/bin` is on your desktop session's PATH. Prefer a local build on Arch. The tarball links system SQLite, ALSA and glibc; this isn't a static binary or an AUR release.

## Field guide

- **1 Village.** Hover for names or group sizes. Select a creature for a profile; **Details** (`I`) shows kernel data and the mascot's own performance. Click a group to list members, or the forest house, workshop or spirit gate to filter by habitat. Drag or use arrows to pan, `+` / `-` or wheel to zoom, `0` for home. Pan down for the tunnels. Pale spirits are brief farewells; purple ghosts are observed zombies.
- **2 Residents.** `/` searches short names or PID. Arrows and Enter choose a result; Esc ends typing. `T` cycles tree/CPU/RSS order, `F` filters species, `X` folds a branch in unfiltered tree view. In a profile use `G` for family, `B` for parent, `J` for first child, `D` to search descendants. `--` means unavailable; `!` marks stale rows. CPU is percent **of one logical core** and can exceed 100%. RSS includes shared pages. The CPU strip scales to its observed peak; dots indicate missing data.
- **3 Petdex.** Discoveries use observed short names, not verified application IDs. Select a family to favorite it. `Y` shows earned milestones; `5` previews and toggles local packs. Import/export/remove via the [pack CLI](docs/packs.md); restart after external changes. A pack can restyle representatives and guide placement, not run code or change readings.
- **4 Journal.** Browse recent activity, `F` to filter, Enter for evidence and again to follow a link. `U` opens day summaries. New summaries use the local day, legacy summaries stay UTC. **Replay** (`R`) opens the recent timeline. Click the rail or use left/right; Space toggles playback, `V` cycles 1×/2×/4× recorded time, `[` and `]` jump to marked events. Time discontinuities and known gaps pause playback. Inspect and search the past like the present. `R` returns live. Layout is reconstructed; the sampler keeps going.

**? / F1** opens the field guide. **Settings** (`6`) toggles low power `L`, reduced motion `M`, night `N`, weather `W`, sound `S`, CPU guard `A` and recording `P`. Sound starts muted. `7` opens raw diagnostics and the weather explanation. Pressure uses PSI where available, otherwise labeled proxies. See [telemetry](docs/telemetry.md), [simulation](docs/world.md) and [audio](docs/audio.md).

**C Pocket** switches the same window to a small companion for the selected resident, otherwise the last pin or mascot. Click to restore. `H` rests the display and audio until H again. `Q` quits outside search. Esc dismisses transient views.

## Settings and privacy

Session controls don't overwrite your file. Run `mochida config defaults` for version 1 TOML. Place overrides in `$XDG_CONFIG_HOME/mochida/config.toml` (default `~/.config/mochida/config.toml`) and run `mochida config validate`. Missing keys use defaults. Unknown fields or invalid bounds fail validation; launching with invalid config warns and falls back to defaults **without recording**.

```toml
version = 1
interval = 1       # seconds, 1..20; eco minimum 3, hidden/rest minimum 5
fps = 30           # ambient ceiling 1..30; input can request up to 30 Hz
companion_fps = 8  # 1..15
scale = 0          # auto; 1..4 request integer scale, limited to fit
gpu_interval = 5   # 0 off or 3..300 seconds
sensitivity = 1.0  # 0 disables alerts; up to 2
ambient = 28       # 0..100 after unmuting
effects = 50
history = true
days = 7           # 1..365
mib = 100          # 16..512, soft main database budget
```

Other booleans: `floating`, `low_power`, `reduced_motion`, `night` default false; `weather` and `adaptive` true. No control sends process signals. By default recorded names, IDs, timestamps and resource data stay in `$XDG_DATA_HOME/mochida/history.sqlite3` (default `~/.local/share/mochida`); **not encrypted**. No argv, exe paths or environment collection. Use `--no-history` to avoid telemetry persistence. `mochida history export FILE` creates a new JSONL file; `mochida history clear --yes` erases the archive **including favorites and diary**, not existing exports or packs. Close other instances before clearing. A byte limit can shorten retention considerably. See [storage, limits and recovery](docs/history.md).

## Compatibility and troubleshooting

| Environment | Behavior |
|---|---|
| X11 | Standard software window; tested on Xvfb and a windowed desktop. WM controls placement and may honor `floating` in pocket mode. |
| Wayland | Tested via Weston with DISPLAY unset. Normal toplevel, no layer-shell, global positioning or click-through. Compositor may override size and decorations. |
| No display | `--headless` prints one sample per line; redirect securely or use `--samples N`. No audio or window. |
| Restricted procfs | Some tasks or fields may be absent. Check `doctor`, process permissions and `/proc` availability; don't elevate privileges. |
| Missing sound or GPU | Leave sound muted, build without audio, or set `gpu_interval = 0`. No GPU required. |

On mixed desktops unset `WAYLAND_DISPLAY` to choose X11 or unset `DISPLAY` to test native Wayland. Occlusion depends on backend notification; H is the explicit fallback. The bitmap font is ASCII only; Unicode search works with typed key events but glyphs outside the font show `?`. No screen-reader tree or full IME support.

See [reproduction and measurements](docs/reproduce.md), [delivery scope](docs/report.md), [design decisions](docs/decisions.md), [Linux CI](docs/ci.md) and [contributing](CONTRIBUTING.md). Code, [original art](docs/art.md), original 6×8 text font and synthesized sounds MIT. Pack-specific licenses are in each manifest. Display glyphs via `font8x8` (MIT, public-domain bitmap data).
