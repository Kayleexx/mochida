#!/usr/bin/env bash
# Install, upgrade or remove mochida without a package manager.
#
#   bash scripts/install.sh --destdir /tmp/stage        # package staging
#   sudo bash scripts/install.sh                        # /usr/local
#   bash scripts/install.sh --prefix "$HOME/.local"
#   bash scripts/install.sh --uninstall [--prefix ...]
#
# The script never touches configuration, history or saved preferences:
# ~/.config/mochida and ~/.local/share/mochida survive an uninstall so an
# upgrade and a reinstall keep your data.
set -euo pipefail

prefix=/usr/local
destdir=
uninstall=0
binary=target/release/mochida
build=1

while [ $# -gt 0 ]; do
  case "$1" in
    --prefix) prefix=${2:?--prefix needs a path}; shift 2 ;;
    --destdir) destdir=${2:?--destdir needs a path}; shift 2 ;;
    --binary) binary=${2:?--binary needs a path}; shift 2 ;;
    --no-build) build=0; shift ;;
    --uninstall) uninstall=1; shift ;;
    -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

root=${destdir%/}
bin="$root$prefix/bin/mochida"
app="$root$prefix/share/applications/mochida.desktop"
icon="$root$prefix/share/icons/hicolor/96x96/apps/mochida.png"
doc="$root$prefix/share/doc/mochida"

if [ "$uninstall" = 1 ]; then
  rm -f "$bin" "$app" "$icon"
  rm -rf "$doc"
  if [ -z "$destdir" ] && command -v update-desktop-database >/dev/null; then
    update-desktop-database "$prefix/share/applications" >/dev/null 2>&1 || true
  fi
  echo "removed mochida from ${root}${prefix}"
  echo "kept user data: \${XDG_CONFIG_HOME:-~/.config}/mochida and \${XDG_DATA_HOME:-~/.local/share}/mochida"
  exit 0
fi

if [ "$build" = 1 ]; then
  cargo build --release --locked ${MOCHIDA_FEATURES:+--features "$MOCHIDA_FEATURES"}
fi
[ -x "$binary" ] || { echo "missing binary: $binary" >&2; exit 1; }

install -Dm755 "$binary" "$bin"
install -Dm644 packaging/mochida.desktop "$app"
install -Dm644 packaging/mochida.png "$icon"
install -Dm644 LICENSE "$doc/LICENSE"
install -Dm644 README.md "$doc/README.md"
for file in docs/*.md; do install -Dm644 "$file" "$doc/$(basename "$file")"; done
for pack in packs/*.toml; do install -Dm644 "$pack" "$doc/packs/$(basename "$pack")"; done

if [ -z "$destdir" ]; then
  if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate "$app"
  fi
  if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$prefix/share/applications" >/dev/null 2>&1 || true
  fi
  if command -v gtk-update-icon-cache >/dev/null; then
    gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" >/dev/null 2>&1 || true
  fi
fi

echo "installed mochida to ${root}${prefix}/bin/mochida"
if [ -z "$destdir" ]; then
  echo "run 'mochida' for the village, 'mochida --headless --samples 1' for JSON"
fi
