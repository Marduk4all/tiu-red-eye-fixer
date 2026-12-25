#!/usr/bin/env bash
# Richtet „TIU Red-Eye Fixer“ unter Linux als Programm im Startmenü ein (KDE, GNOME, …),
# damit es ohne Terminal-Fenster startet. Installiert für den aktuellen Benutzer:
#   ~/.local/bin/tiu-red-eye-fixer-gui, Icon und .desktop-Eintrag.
#
# Aufruf:  scripts/linux-desktop.sh [GUI-Binary]
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
bin="${1:-$root/target/release/tiu-red-eye-fixer-gui}"
if [ $# -eq 0 ]; then
  (cd "$root" && cargo build --release -p tiu-red-eye-fixer-gui)
fi
[ -x "$bin" ] || { echo "GUI-Binary fehlt: $bin" >&2; exit 1; }

data="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 "$bin" "$HOME/.local/bin/tiu-red-eye-fixer-gui"
install -Dm644 "$root/assets/icon-256.png" "$data/icons/hicolor/256x256/apps/tiu-red-eye-fixer.png"
install -Dm644 /dev/stdin "$data/applications/tiu-red-eye-fixer.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=TIU Red-Eye Fixer
GenericName=PDF-Kompressor
Comment=Gescannte Dokumente zu kleinen PDFs komprimieren
Exec=$HOME/.local/bin/tiu-red-eye-fixer-gui %F
Icon=tiu-red-eye-fixer
Terminal=false
Categories=Office;Graphics;
MimeType=application/pdf;image/png;image/jpeg;image/tiff;inode/directory;
DESKTOP
command -v update-desktop-database >/dev/null && update-desktop-database "$data/applications" || true
echo "Installiert: $data/applications/tiu-red-eye-fixer.desktop"
