#!/usr/bin/env bash
set -euo pipefail

# Package Subtract's symmetric dock applets (cosmic-app-list, cosmic-panel-button,
# cosmic-applet-minimize) into subtract-dock-applets_<version>_<arch>.deb.
# Installs binaries into /usr/libexec/subtract/ (zero /usr/bin conflicts with cosmic-applets).

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(python3 -c "import json; print(json.load(open('$ROOT/palette.json'))['meta']['version'])")"
ARCH="$(dpkg --print-architecture)"
PKG_NAME="subtract-dock-applets"

SRC_DIR="$ROOT/build/cosmic-applets"
BIN_DIR="$SRC_DIR/target/release"

if [[ ! -x "$BIN_DIR/cosmic-app-list" || ! -x "$BIN_DIR/cosmic-panel-button" || ! -x "$BIN_DIR/cosmic-applet-minimize" ]]; then
  bash "$ROOT/scripts/build_dock_applets.sh" --build-only
fi

STAGE="$ROOT/build/deb/${PKG_NAME}_${VERSION}_${ARCH}"
DIST="$ROOT/dist"
OUT_DEB="$DIST/${PKG_NAME}_${VERSION}_${ARCH}.deb"

rm -rf "$STAGE"
mkdir -p \
  "$STAGE/DEBIAN" \
  "$STAGE/usr/libexec/subtract" \
  "$DIST"

install -m 0755 "$BIN_DIR/cosmic-app-list" "$STAGE/usr/libexec/subtract/subtract-cosmic-app-list"
install -m 0755 "$BIN_DIR/cosmic-panel-button" "$STAGE/usr/libexec/subtract/subtract-cosmic-panel-button"
install -m 0755 "$BIN_DIR/cosmic-applet-minimize" "$STAGE/usr/libexec/subtract/subtract-cosmic-applet-minimize"

if command -v strip >/dev/null 2>&1; then
  strip --strip-unneeded \
    "$STAGE/usr/libexec/subtract/subtract-cosmic-app-list" \
    "$STAGE/usr/libexec/subtract/subtract-cosmic-panel-button" \
    "$STAGE/usr/libexec/subtract/subtract-cosmic-applet-minimize" || true
fi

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
Description: Subtract symmetric dock applets for Pop!_OS COSMIC
 Patched COSMIC dock applets (cosmic-app-list, cosmic-panel-button,
 cosmic-applet-minimize) installed into /usr/libexec/subtract with zero
 conflicts against system cosmic-applets packages. Activated per-user via
 subtract-apply for tight, symmetric 1:1 square dock hover tiles and
 concentric corner rounding, and fully reversible via subtract-revert.
EOF

find "$STAGE" -type d -exec chmod 0755 {} +

fakeroot dpkg-deb --build "$STAGE" "$OUT_DEB"
echo "Built package: $OUT_DEB"
