# Packaging and installation

mochida ships as a single native binary. There is no daemon, no network access
and no root requirement. Everything below was verified in a clean cloud guest
(Ubuntu 24.04, Linux 6.1, x86-64) unless marked otherwise.

## Verified in cloud

| Step | Command | Result |
| --- | --- | --- |
| Release build | `cargo build --workspace --release --locked` | binary `target/release/mochida` |
| Staged tarball | `bash scripts/package.sh` | `target/mochida-<arch>-linux.tar.gz` with binary, desktop entry, icon, licence, docs and packs |
| Clean install | `bash scripts/install.sh --destdir /tmp/stage --no-build` | files under `usr/local/{bin,share}` |
| Upgrade | rerun the same install | replaces the binary, keeps user data |
| Uninstall | `bash scripts/install.sh --destdir /tmp/stage --uninstall` | removes installed files, keeps `~/.config/mochida` and `~/.local/share/mochida` |
| Headless build | `cargo build --release --locked --no-default-features` | no winit, softbuffer, font8x8 or alsa in the binary |
| GUI without audio | `cargo build --release --locked --features gui` | no ALSA runtime dependency |
| Old archive compatibility | `python3 scripts/compatibility.py` | 0.1.0 archives from the previous head open, summarise and replay |

## Runtime dependencies

One of these sets, not both:

- GUI: `wayland` or `libx11` and its XCB libraries, `libxkbcommon`,
  `libxkbcommon-x11`, `libx11-xcb`, `libxi`, `libxcursor`, `libxrandr`,
  `sqlite3`, and `alsa-lib` only when built with the default `audio` feature.
- Headless (`--no-default-features`): `sqlite3` only.

Optional at runtime: `notify-send` for desktop notifications, `wl-copy` or
`xclip`/`xsel` for clipboard copying, `/proc/pressure` for pressure stalls,
`/sys/class/power_supply` for battery state, `/sys/class/thermal` or hwmon for
temperatures, `/dev/dri` and `--features nvml` for GPU telemetry. Every missing
capability degrades to an explicit unavailable state, never to a zero.

## Build dependencies (Debian/Ubuntu)

```sh
sudo apt install build-essential pkg-config libsqlite3-dev libasound2-dev \
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-xcb-dev \
  libxi-dev libxcursor-dev libxrandr-dev
cargo build --release --locked
sudo bash scripts/install.sh --no-build      # or: install -Dm755 target/release/x ~/.local/bin/mochida
```

## Build dependencies (Arch)

```sh
sudo pacman -S --needed base-devel rust sqlite alsa-lib wayland \
  libxkbcommon libxkbcommon-x11 libx11 libxcb libxi libxcursor libxrandr
cargo build --release --locked
```

The PKGBUILD in `packaging/PKGBUILD` builds the same tree offline from a local
`mochida-$pkgver.tar.gz`:

```sh
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner \
  -czf /tmp/mochida-0.1.0.tar.gz --exclude target --exclude .git \
  --transform 's,^,mochida-0.1.0/,' .
cd packaging && cp PKGBUILD /tmp/ && cd /tmp && makepkg -si
```

Nothing is published to the AUR, a distribution repository or GitHub Releases
from this repository; the PKGBUILD is provided for local review.

## Data locations

| Path | Contents | Survives uninstall |
| --- | --- | --- |
| `${XDG_CONFIG_HOME:-~/.config}/mochida/config.toml` | preferences, watches, favourites | yes |
| `${XDG_DATA_HOME:-~/.local/share}/mochida/history.sqlite3` | recorded samples, journal, Petdex, awards | yes |
| `${XDG_DATA_HOME:-~/.local/share}/mochida/packs` | installed sprite packs | yes |
| `${XDG_CACHE_HOME:-~/.cache}/mochida` | transient caches | yes |

`mochida history reset-all --yes` is the explicit way to erase discoveries and
favourites as well as the recording.

## Configuration writes

`Preferences -> Save` writes the whole file atomically:

1. an advisory `flock` on `config.toml.lock` serialises cooperating mochida
   instances, with a bounded 1 s wait before reporting "another instance is
   saving preferences";
2. the file revision is re-read inside the lock, so a change made by another
   instance or an external editor is reported as "preferences changed on disk;
   reopen before saving" instead of being overwritten;
3. the new text is written to a private temporary file, fsynced, renamed over
   the target and the directory is fsynced.

External editors do not participate in the advisory lock, so a save can still
lose an edit that lands inside the same millisecond window. The revision check
makes that window very small and always fails loudly rather than silently.
Saving rewrites the entire file, so comments and unknown fields are replaced by
current preferences; keep a copy if you maintain hand-written comments.
