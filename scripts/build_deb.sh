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
  "$STAGE/usr/share/clean-cosmic/cosmic" \
  "$STAGE/usr/share/cosmic" \
  "$STAGE/usr/share/cosmic-layouts/$LAYOUT_ID" \
  "$STAGE/usr/bin" \
  "$STAGE/etc/environment.d" \
  "$STAGE/etc/skel/.config/cosmic" \
  "$DIST"

# 1. Higher-priority system defaults (no conflicts with Pop!_OS packages)
cp -a "$ROOT/generated/cosmic/." "$STAGE/usr/share/clean-cosmic/cosmic/"

# 2. Native COSMIC Theme Bundles (zero file conflicts with upstream bundles)
cp -a "$ROOT/generated/theme-bundles/." "$STAGE/usr/share/cosmic/"

# 3. Native COSMIC Layout preset (zero file conflicts with upstream layouts)
cp -a "$ROOT/generated/layout/$LAYOUT_ID/." "$STAGE/usr/share/cosmic-layouts/$LAYOUT_ID/"

# 4. Defaults for newly created user accounts
cp -a "$ROOT/generated/cosmic/." "$STAGE/etc/skel/.config/cosmic/"

# 5. Prepend /usr/share/clean-cosmic to XDG_DATA_DIRS so COSMIC picks up clean defaults first
cat > "$STAGE/etc/environment.d/90-clean-cosmic.conf" <<'EOF'
XDG_DATA_DIRS=/usr/share/clean-cosmic:/usr/local/share:/usr/share
EOF

# 6. Helper CLI commands for existing users
install -m 0755 "$ROOT/bin/clean-cosmic-apply" "$STAGE/usr/bin/clean-cosmic-apply"
install -m 0755 "$ROOT/bin/clean-cosmic-revert" "$STAGE/usr/bin/clean-cosmic-revert"

# 7. Debian package metadata
cat > "$STAGE/DEBIAN/control" <<EOF
Package: ${PKG_NAME}
Version: ${VERSION}
Section: x11
Priority: optional
Architecture: all
Maintainer: Andrew <andrew@localhost>
Recommends: fonts-inter, fonts-jetbrains-mono, papirus-icon-theme
Description: Clean, minimal, frosted UX defaults for Pop!_OS COSMIC
 Provides a restrained, frosted-glass COSMIC theme (Dark & Light),
 floating-by-default window management without thick active hints,
 compact headerbars, deduplicated top bar + floating dock layout,
 native COSMIC Theme Bundles, and safe apply/revert helpers.
EOF

cat > "$STAGE/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
echo "clean-cosmic installed!"
echo "  - New users receive clean-cosmic defaults automatically."
echo "  - Existing users can run: clean-cosmic-apply"
echo "  - To roll back anytime:   clean-cosmic-revert"
EOF
chmod 0755 "$STAGE/DEBIAN/postinst"

# Ensure clean permissions
find "$STAGE" -type d -exec chmod 0755 {} +

fakeroot dpkg-deb --build "$STAGE" "$OUT_DEB"
echo "Built package: $OUT_DEB"
