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
  "$STAGE/usr/share/${PKG_NAME}/ghostty" \
  "$STAGE/usr/share/${PKG_NAME}/applications" \
  "$STAGE/usr/share/${PKG_NAME}/branding" \
  "$STAGE/usr/share/backgrounds/${PKG_NAME}" \
  "$STAGE/usr/share/icons" \
  "$STAGE/usr/share/pixmaps/faces" \
  "$STAGE/usr/share/plymouth/themes/${PKG_NAME}" \
  "$STAGE/usr/share/cosmic" \
  "$STAGE/usr/share/cosmic-layouts/$LAYOUT_ID" \
  "$STAGE/usr/bin" \
  "$STAGE/etc/environment.d" \
  "$STAGE/etc/systemd/system/cosmic-greeter.service.d" \
  "$STAGE/etc/xdg/autostart" \
  "$STAGE/etc/skel/.config/cosmic" \
  "$STAGE/etc/skel/.config/ghostty" \
  "$DIST"

# 1. Higher-priority system defaults (zero conflicts with Pop!_OS packages)
cp -a "$ROOT/generated/cosmic/." "$STAGE/usr/share/${PKG_NAME}/cosmic/"
cp -a "$ROOT/generated/ghostty/." "$STAGE/usr/share/${PKG_NAME}/ghostty/"
cp -a "$ROOT/generated/applications/." "$STAGE/usr/share/${PKG_NAME}/applications/"
cp -a "$ROOT/generated/branding/." "$STAGE/usr/share/${PKG_NAME}/branding/"

# 1b. Subtract default light/dark wallpapers (+ matte paper/stone & branded login variants)
cp -a "$ROOT/generated/wallpapers/." "$STAGE/usr/share/backgrounds/${PKG_NAME}/"

# 1c. Translucent Liquid Glass icon themes + canonical hicolor solid thick dash symbolic icon
cp -a "$ROOT/generated/icons/." "$STAGE/usr/share/icons/"

# 1d. Subtract Plymouth boot/load/LUKS theme & login screen avatars
cp -a "$ROOT/generated/plymouth/${PKG_NAME}/." "$STAGE/usr/share/plymouth/themes/${PKG_NAME}/"
install -m 0644 "$ROOT/generated/branding/subtract-avatar-stone.png" "$STAGE/usr/share/pixmaps/faces/subtract-stone.png"
install -m 0644 "$ROOT/generated/branding/subtract-avatar-paper.png" "$STAGE/usr/share/pixmaps/faces/subtract-paper.png"

# 1e. Ensure cosmic-greeter sees /usr/share/subtract in XDG_DATA_DIRS
cat > "$STAGE/etc/systemd/system/cosmic-greeter.service.d/90-${PKG_NAME}.conf" <<EOF
# Managed by subtract
[Service]
Environment=XDG_DATA_DIRS=/usr/share/${PKG_NAME}:/usr/local/share:/usr/share
EOF
chmod 0644 "$STAGE/etc/systemd/system/cosmic-greeter.service.d/90-${PKG_NAME}.conf"

# 2. Native COSMIC Theme Bundles (Subtract Dark & Subtract Light)
cp -a "$ROOT/generated/theme-bundles/." "$STAGE/usr/share/cosmic/"

# 3. Native COSMIC Layout preset (Subtract)
cp -a "$ROOT/generated/layout/$LAYOUT_ID/." "$STAGE/usr/share/cosmic-layouts/$LAYOUT_ID/"

# 4. Defaults for newly created user accounts
cp -a "$ROOT/generated/cosmic/." "$STAGE/etc/skel/.config/cosmic/"
cp -a "$ROOT/generated/ghostty/." "$STAGE/etc/skel/.config/ghostty/"

# 5. Prepend /usr/share/subtract to XDG_DATA_DIRS so COSMIC picks up Subtract defaults first
cat > "$STAGE/etc/environment.d/90-${PKG_NAME}.conf" <<EOF
XDG_DATA_DIRS=/usr/share/${PKG_NAME}:/usr/local/share:/usr/share
EOF
chmod 0644 "$STAGE/etc/environment.d/90-${PKG_NAME}.conf"

# 6. Helper CLI commands for existing users
install -m 0755 "$ROOT/bin/${PKG_NAME}-apply" "$STAGE/usr/bin/${PKG_NAME}-apply"
install -m 0755 "$ROOT/bin/${PKG_NAME}-revert" "$STAGE/usr/bin/${PKG_NAME}-revert"
install -m 0755 "$ROOT/bin/${PKG_NAME}-hidpi" "$STAGE/usr/bin/${PKG_NAME}-hidpi"
install -m 0755 "$ROOT/bin/${PKG_NAME}-session-sync" "$STAGE/usr/bin/${PKG_NAME}-session-sync"
install -m 0755 "$ROOT/bin/${PKG_NAME}-icons-install" "$STAGE/usr/bin/${PKG_NAME}-icons-install"
install -m 0755 "$ROOT/bin/${PKG_NAME}-gtk-install" "$STAGE/usr/bin/${PKG_NAME}-gtk-install"
install -m 0755 "$ROOT/bin/${PKG_NAME}-branding" "$STAGE/usr/bin/${PKG_NAME}-branding"
for helper in apps remote doctor; do
  install -m 0755 "$ROOT/bin/${PKG_NAME}-${helper}" "$STAGE/usr/bin/${PKG_NAME}-${helper}"
done
mkdir -p "$STAGE/usr/share/${PKG_NAME}/remote"
cp -a "$ROOT/remote/." "$STAGE/usr/share/${PKG_NAME}/remote/"
install -m 0755 "$ROOT/scripts/mactahoe_glass.py" "$STAGE/usr/share/${PKG_NAME}/mactahoe_glass.py"
install -m 0755 "$ROOT/scripts/build_wayvnc_deb.sh" "$STAGE/usr/share/${PKG_NAME}/build_wayvnc_deb.sh"
mkdir -p "$STAGE/usr/share/${PKG_NAME}/patches"
install -m 0644 "$ROOT/patches/neatvnc-async-resize.patch" "$STAGE/usr/share/${PKG_NAME}/patches/neatvnc-async-resize.patch"

# 6b. Login autostart helper to keep Parallels 2x Retina HiDPI and macOS traffic lights persisted across reboots
cat > "$STAGE/etc/xdg/autostart/${PKG_NAME}-session-sync.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Subtract Session Sync
Comment=Keeps Parallels 2x Retina HiDPI and macOS left-side traffic lights synced on COSMIC login
Exec=/usr/bin/${PKG_NAME}-session-sync
OnlyShowIn=COSMIC;
NoDisplay=true
X-GNOME-Autostart-enabled=true
EOF
chmod 0644 "$STAGE/etc/xdg/autostart/${PKG_NAME}-session-sync.desktop"

# 7. Debian package metadata
cat > "$STAGE/DEBIAN/control" <<EOF
Package: ${PKG_NAME}
Version: ${VERSION}
Section: x11
Priority: optional
Architecture: all
Maintainer: Andrew <andrew@localhost>
Homepage: https://github.com/asomervell/subtract
Depends: python3, libglib2.0-bin, gsettings-desktop-schemas, dconf-gsettings-backend
Recommends: subtract-icons, ghostty, fonts-inter, fonts-inter-variable, fonts-jetbrains-mono, elementary-icon-theme, papirus-icon-theme
Suggests: subtract-settings
Description: Subtract — minimal translucent glass UX for Pop!_OS COSMIC
 A calm, distraction-free, pointer-first aesthetic for Pop!_OS COSMIC:
 translucent frosted glass, ultra-clean Inter + JetBrains Mono typography,
 floating windows without thick active borders, compact titlebars,
 natural trackpad scrolling, deduplicated menu bar + floating glass dock,
 native Subtract Dark/Light Theme Bundles, automatic Parallels 2x Retina
 HiDPI + ARM64 store polish, and safe apply/revert helpers.
EOF

cat > "$STAGE/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e

AMD64_APPSTREAM="/usr/share/app-info/yaml/pop_artful-extra_amd64.yml.gz"
AMD64_DIVERT="/usr/share/doc/appstream-data-pop/pop_artful-extra_amd64.yml.gz.disabled"

# On ARM64, hide amd64-only Pop!_OS catalog entries from COSMIC Store (survives apt upgrades)
if [ "$1" = "configure" ] && [ "$(dpkg --print-architecture)" = "arm64" ]; then
  if [ -e "$AMD64_APPSTREAM" ] && [ -z "$(dpkg-divert --list "$AMD64_APPSTREAM" 2>/dev/null)" ]; then
    mkdir -p "$(dirname "$AMD64_DIVERT")"
    dpkg-divert --package subtract --rename --divert "$AMD64_DIVERT" --add "$AMD64_APPSTREAM" >/dev/null
    echo "Subtract: hid amd64-only COSMIC Store catalog entries on ARM64."
  fi
fi

# Refresh icon caches for Subtract Glass icon themes & hicolor
if [ "$1" = "configure" ] && command -v gtk-update-icon-cache >/dev/null 2>&1; then
  for t in Subtract-Glass-Light Subtract-Glass-Dark Subtract-Glass-Color hicolor; do
    [ -d "/usr/share/icons/$t" ] && gtk-update-icon-cache -f -q "/usr/share/icons/$t" 2>/dev/null || true
  done
fi

# Register Subtract Plymouth boot/load theme and sync cosmic-greeter branding
if [ "$1" = "configure" ] && [ -x /usr/bin/subtract-branding ]; then
  /usr/bin/subtract-branding --apply || true
fi

echo "Subtract installed!"
echo "  - New users receive Subtract defaults automatically."
echo "  - Existing users can run: subtract-apply"
echo "  - Boot & login branding:  subtract-branding --status"
echo "  - Parallels 2x Retina:    subtract-hidpi (also runs automatically at login)"
echo "  - To roll back anytime:   subtract-revert"
EOF
chmod 0755 "$STAGE/DEBIAN/postinst"

cat > "$STAGE/DEBIAN/prerm" <<'EOF'
#!/bin/sh
set -e

if [ "$1" = "remove" ] || [ "$1" = "purge" ]; then
  if [ -x /usr/bin/subtract-branding ]; then
    /usr/bin/subtract-branding --revert || true
  fi
fi
EOF
chmod 0755 "$STAGE/DEBIAN/prerm"

cat > "$STAGE/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e

AMD64_APPSTREAM="/usr/share/app-info/yaml/pop_artful-extra_amd64.yml.gz"

if [ "$1" = "remove" ] || [ "$1" = "purge" ]; then
  if [ "$(dpkg-divert --listpackage "$AMD64_APPSTREAM" 2>/dev/null)" = "subtract" ]; then
    dpkg-divert --package subtract --rename --remove "$AMD64_APPSTREAM" >/dev/null
  fi
fi
EOF
chmod 0755 "$STAGE/DEBIAN/postrm"

find "$STAGE" -type d -exec chmod 0755 {} +

fakeroot dpkg-deb --build "$STAGE" "$OUT_DEB"
echo "Built package: $OUT_DEB"
