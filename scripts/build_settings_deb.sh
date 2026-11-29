#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(python3 -c "import json; print(json.load(open('$ROOT/palette.json'))['meta']['version'])")"
ARCH="$(dpkg --print-architecture)"
PKG_NAME="subtract-settings"

BIN="$ROOT/settings/target/release/subtract-settings"
if [[ ! -x "$BIN" ]]; then
  echo "Building $PKG_NAME ($ARCH)..."
  (
    cd "$ROOT/settings"
    [[ -f "$HOME/.cargo/env" ]] && source "$HOME/.cargo/env"
    cargo build --release
  )
fi

STAGE="$ROOT/build/deb/${PKG_NAME}_${VERSION}_${ARCH}"
DIST="$ROOT/dist"
OUT_DEB="$DIST/${PKG_NAME}_${VERSION}_${ARCH}.deb"

rm -rf "$STAGE"
mkdir -p \
  "$STAGE/DEBIAN" \
  "$STAGE/usr/bin" \
  "$STAGE/usr/share/applications" \
  "$STAGE/usr/share/icons/hicolor/scalable/apps" \
  "$DIST"

install -m 0755 "$BIN" "$STAGE/usr/bin/subtract-settings"
install -m 0644 \
  "$ROOT/settings/resources/com.subtract.Settings.desktop" \
  "$STAGE/usr/share/applications/com.subtract.Settings.desktop"
install -m 0644 \
  "$ROOT/settings/resources/icons/hicolor/scalable/apps/com.subtract.Settings.svg" \
  "$STAGE/usr/share/icons/hicolor/scalable/apps/com.subtract.Settings.svg"

cat > "$STAGE/DEBIAN/control" <<EOF
Package: ${PKG_NAME}
Version: ${VERSION}
Section: x11
Priority: optional
Architecture: ${ARCH}
Maintainer: Andrew <andrew@localhost>
Homepage: https://github.com/asomervell/subtract
Depends: libc6, libxkbcommon0, libwayland-client0
Recommends: subtract
Description: Subtract Settings — native COSMIC settings app for Subtract
 A native libcosmic settings companion for the Subtract desktop experience
 on Pop!_OS COSMIC: live Paper/Stone switching, frosted glass intensity and
 bar opacity controls, top bar & floating dock tuning, pointer-first window
 and touchpad settings, and one-click apply/revert helpers.
EOF

cat > "$STAGE/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q /usr/share/icons/hicolor || true
EOF
chmod 0755 "$STAGE/DEBIAN/postinst"

find "$STAGE" -type d -exec chmod 0755 {} +

fakeroot dpkg-deb --build "$STAGE" "$OUT_DEB"
echo "Built package: $OUT_DEB"
