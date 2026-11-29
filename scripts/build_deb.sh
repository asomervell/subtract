#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(python3 -c "import json; print(json.load(open('$ROOT/palette.json'))['meta']['version'])")"
PKG_NAME="$(python3 -c "import json; print(json.load(open('$ROOT/palette.json'))['meta']['package_name'])")"
LAYOUT_ID="$(python3 -c "import json; print(json.load(open('$ROOT/palette.json'))['meta']['layout_id'])")"

STAGE="$ROOT/build/deb/${PKG_NAME}_${VERSION}_all"
DIST="$ROOT/dist"
OUT_DEB="$DIST/${PKG_NAME}_${VERSION}_all.deb"

rm -rf "$STAGE"
mkdir -p \
  "$STAGE/DEBIAN" \
  "$STAGE/usr/share/${PKG_NAME}/cosmic" \
  "$STAGE/usr/share/backgrounds/${PKG_NAME}" \
  "$STAGE/usr/share/cosmic" \
  "$STAGE/usr/share/cosmic-layouts/$LAYOUT_ID" \
  "$STAGE/usr/bin" \
  "$STAGE/etc/environment.d" \
  "$STAGE/etc/skel/.config/cosmic" \
  "$DIST"

# 1. Higher-priority system defaults (zero conflicts with Pop!_OS packages)
cp -a "$ROOT/generated/cosmic/." "$STAGE/usr/share/${PKG_NAME}/cosmic/"

# 1b. Bespoke Subtract cotton-paper & architectural-stone wallpapers
cp -a "$ROOT/generated/wallpapers/." "$STAGE/usr/share/backgrounds/${PKG_NAME}/"

# 2. Native COSMIC Theme Bundles (Subtract Dark & Subtract Light)
cp -a "$ROOT/generated/theme-bundles/." "$STAGE/usr/share/cosmic/"

# 3. Native COSMIC Layout preset (Subtract)
cp -a "$ROOT/generated/layout/$LAYOUT_ID/." "$STAGE/usr/share/cosmic-layouts/$LAYOUT_ID/"

# 4. Defaults for newly created user accounts
cp -a "$ROOT/generated/cosmic/." "$STAGE/etc/skel/.config/cosmic/"

# 5. Prepend /usr/share/subtract to XDG_DATA_DIRS so COSMIC picks up Subtract defaults first
cat > "$STAGE/etc/environment.d/90-${PKG_NAME}.conf" <<EOF
XDG_DATA_DIRS=/usr/share/${PKG_NAME}:/usr/local/share:/usr/share
EOF

# 6. Helper CLI commands for existing users
install -m 0755 "$ROOT/bin/${PKG_NAME}-apply" "$STAGE/usr/bin/${PKG_NAME}-apply"
install -m 0755 "$ROOT/bin/${PKG_NAME}-revert" "$STAGE/usr/bin/${PKG_NAME}-revert"

# 7. Debian package metadata
cat > "$STAGE/DEBIAN/control" <<EOF
Package: ${PKG_NAME}
Version: ${VERSION}
Section: x11
Priority: optional
Architecture: all
Maintainer: Andrew <andrew@localhost>
Recommends: fonts-inter, fonts-inter-variable, fonts-jetbrains-mono, elementary-icon-theme, papirus-icon-theme
Description: Subtract — minimal translucent glass UX for Pop!_OS COSMIC
 A calm, distraction-free, pointer-first aesthetic for Pop!_OS COSMIC:
 translucent frosted glass, ultra-clean Inter + JetBrains Mono typography,
 floating windows without thick active borders, compact titlebars,
 natural trackpad scrolling, deduplicated menu bar + floating glass dock,
 native Subtract Dark/Light Theme Bundles, and safe apply/revert helpers.
EOF

cat > "$STAGE/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
echo "Subtract installed!"
echo "  - New users receive Subtract defaults automatically."
echo "  - Existing users can run: subtract-apply"
echo "  - To roll back anytime:   subtract-revert"
EOF
chmod 0755 "$STAGE/DEBIAN/postinst"

find "$STAGE" -type d -exec chmod 0755 {} +

fakeroot dpkg-deb --build "$STAGE" "$OUT_DEB"
echo "Built package: $OUT_DEB"
