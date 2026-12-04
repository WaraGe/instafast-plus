#!/usr/bin/env bash
set -euo pipefail

binary=$1
archive=$2
version=$3
staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
app="$staging/InstaFast Plus.app"

mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$binary" "$app/Contents/MacOS/instafast-plus"
cp packaging/macos/Info.plist "$app/Contents/"
/usr/libexec/PlistBuddy -c "Add :CFBundleShortVersionString string $version" "$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleVersion string $version" "$app/Contents/Info.plist"
python3 - "$app/Contents/Resources/AppIcon.icns" <<'PY'
import struct
import sys
from pathlib import Path

png = Path("assets/icon-512.png").read_bytes()
icon = struct.pack(">4sI", b"ic09", len(png) + 8) + png
Path(sys.argv[1]).write_bytes(struct.pack(">4sI", b"icns", len(icon) + 8) + icon)
PY
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ditto -c -k --keepParent "$app" "$archive"
