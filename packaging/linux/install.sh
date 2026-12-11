#!/bin/sh
# Installs BR1 Player for the current user (no root needed):
#   ~/.local/bin/br1-player, its icon, and a menu entry.
# Run it from the unpacked folder:  ./install.sh
set -e
here="$(cd "$(dirname "$0")" && pwd)"
bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"

mkdir -p "$bin" "$data/applications" "$data/icons/hicolor/256x256/apps"
cp "$here/br1-player" "$bin/br1-player"
chmod +x "$bin/br1-player"
cp "$here/br1-player.png" "$data/icons/hicolor/256x256/apps/br1-player.png"
sed "s|^Exec=br1-player|Exec=$bin/br1-player|" "$here/br1-player.desktop" \
    > "$data/applications/br1-player.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" || true

echo "BR1 Player installed. Open it from your app menu, or run: $bin/br1-player"
