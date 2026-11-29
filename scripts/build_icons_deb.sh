#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(python3 -c "import json; print(json.load(open('$ROOT/palette.json'))['meta']['version'])")"
# Pin assets to an audited source revision; generation happens once in CI.
UPSTREAM_REV="839848b9a8a38a92a6936e30c4abe35cc6f2546d"
SOURCE="$ROOT/build/icon-source/$UPSTREAM_REV"
STAGE="$ROOT/build/deb/subtract-icons_${VERSION}_all"
OUTPUT="$ROOT/dist/subtract-icons_${VERSION}_all.deb"

if [[ ! -f "$SOURCE/install.sh" ]]; then
  mkdir -p "$SOURCE"
  ARCHIVE="$(mktemp)"
  trap 'rm -f "$ARCHIVE"' EXIT
  curl --fail --location --retry 3 \
    "https://github.com/vinceliuice/MacTahoe-icon-theme/archive/${UPSTREAM_REV}.tar.gz" -o "$ARCHIVE"
  tar -xzf "$ARCHIVE" --strip-components=1 -C "$SOURCE"
fi

rm -rf "$STAGE"
mkdir -p "$STAGE/DEBIAN" "$STAGE/usr/share/icons" "$STAGE/usr/share/doc/subtract-icons" "$ROOT/dist"
bash "$ROOT/bin/subtract-icons-install" --source "$SOURCE" \
  --dest "$STAGE/usr/share/icons" --no-refresh

for theme in MacTahoe MacTahoe-light MacTahoe-dark MacTahoe-Glass-Light MacTahoe-Glass-Dark MacTahoe-cursors MacTahoe-dark-cursors; do
  test -s "$STAGE/usr/share/icons/$theme/index.theme"
done

cat > "$STAGE/usr/share/doc/subtract-icons/copyright" <<EOF
Upstream-Name: MacTahoe-icon-theme
Source: https://github.com/vinceliuice/MacTahoe-icon-theme
Revision: ${UPSTREAM_REV}

EOF
for license in COPYING LICENSE LICENSE.txt; do
  if [[ -f "$SOURCE/$license" ]]; then
    cat "$SOURCE/$license" >> "$STAGE/usr/share/doc/subtract-icons/copyright"
    break
  fi
done
test "$(wc -c < "$STAGE/usr/share/doc/subtract-icons/copyright")" -gt 1000

cat > "$STAGE/DEBIAN/control" <<EOF
Package: subtract-icons
Version: ${VERSION}
Section: x11
Priority: optional
Architecture: all
Maintainer: Andrew <andrew@localhost>
Homepage: https://github.com/asomervell/subtract
Suggests: subtract
Description: Prebuilt Subtract MacTahoe icons and cursor themes
 MacTahoe base, light and dark themes, cursors, and Subtract's generated
 translucent monochrome light and dark variants. Generated during the
 release build so desktop installation does not regenerate icon assets.
EOF

cat > "$STAGE/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = configure ] && command -v gtk-update-icon-cache >/dev/null 2>&1; then
  for theme in MacTahoe MacTahoe-light MacTahoe-dark MacTahoe-Glass-Light MacTahoe-Glass-Dark; do
    gtk-update-icon-cache -f -q "/usr/share/icons/$theme" 2>/dev/null || true
  done
fi
EOF
find "$STAGE" -type d -exec chmod 0755 {} +
find "$STAGE" -type f -exec chmod 0644 {} +
chmod 0755 "$STAGE/DEBIAN/postinst"
dpkg-deb --root-owner-group --build "$STAGE" "$OUTPUT"
echo "Built pre-generated icon package: $OUTPUT"
