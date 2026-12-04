#!/usr/bin/env bash
set -euo pipefail

binary=${1:?usage: package.sh <binary> <output-appimage>}
output=${2:?usage: package.sh <binary> <output-appimage>}

if [[ ! -x "$binary" ]]; then
  echo "error: binary not found or not executable: $binary" >&2
  exit 1
fi

staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT

appdir="$staging/InstaFastPlus.AppDir"
mkdir -p \
  "$appdir/usr/bin" \
  "$appdir/usr/share/applications" \
  "$appdir/usr/share/icons/hicolor/512x512/apps" \
  "$appdir/usr/share/icons/hicolor/scalable/apps"

install -m 755 "$binary" "$appdir/usr/bin/instafast-plus"
install -m 644 "assets/rocks.instafast.InstaFastPlus.desktop" "$appdir/rocks.instafast.InstaFastPlus.desktop"
install -m 644 "assets/rocks.instafast.InstaFastPlus.desktop" "$appdir/usr/share/applications/rocks.instafast.InstaFastPlus.desktop"
install -m 644 "assets/icon-512.png" "$appdir/rocks.instafast.InstaFastPlus.png"
install -m 644 "assets/icon-512.png" "$appdir/.DirIcon"
install -m 644 "assets/icon-512.png" "$appdir/usr/share/icons/hicolor/512x512/apps/rocks.instafast.InstaFastPlus.png"
install -m 644 "assets/rocks.instafast.InstaFastPlus.svg" "$appdir/usr/share/icons/hicolor/scalable/apps/rocks.instafast.InstaFastPlus.svg"

cat > "$appdir/AppRun" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
HERE="$(dirname "$(readlink -f "${0}")")"
export XDG_DATA_DIRS="${HERE}/usr/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
exec "${HERE}/usr/bin/instafast-plus" "$@"
EOF
chmod 755 "$appdir/AppRun"

appimagetool="${APPIMAGETOOL:-appimagetool}"
if ! command -v "$appimagetool" >/dev/null 2>&1; then
  tool_bin="$staging/appimagetool-x86_64.AppImage"
  curl -fsSL -o "$tool_bin" \
    "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
  chmod +x "$tool_bin"
  appimagetool="$tool_bin"
fi

mkdir -p "$(dirname "$output")"
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$appimagetool" --no-appstream "$appdir" "$output"
chmod 755 "$output"
