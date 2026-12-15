#!/usr/bin/env bash
set -euo pipefail
cargo build --workspace --release --locked
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
install -Dm755 target/release/mochida "$stage/bin/mochida"
install -Dm644 packaging/mochida.desktop "$stage/share/applications/mochida.desktop"
install -Dm644 packaging/mochida.png "$stage/share/icons/hicolor/96x96/apps/mochida.png"
install -Dm644 LICENSE "$stage/share/licenses/mochida/LICENSE"
install -Dm644 README.md "$stage/share/doc/mochida/README.md"
for f in packs/*.toml; do install -Dm644 "$f" "$stage/share/doc/mochida/$f"; done
cp -r docs "$stage/share/doc/mochida/"
desktop-file-validate "$stage/share/applications/mochida.desktop"
env -u DISPLAY -u WAYLAND_DISPLAY XDG_CONFIG_HOME="$stage" XDG_DATA_HOME="$stage" "$stage/bin/mochida" --headless --no-history --samples 1 >/dev/null
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -C "$stage" -czf "target/mochida-$(uname -m)-linux.tar.gz" bin share
