#!/usr/bin/env bash
# Private WayVNC runtime: no replacement of Ubuntu's libraries or X11 server.
set -euo pipefail
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
resize_patch="$script_dir/../patches/neatvnc-async-resize.patch"
[[ -f "$resize_patch" ]] || resize_patch="$script_dir/patches/neatvnc-async-resize.patch"
[[ -f "$resize_patch" ]] || { echo "Missing NeatVNC resize patch" >&2; exit 1; }
INSTALL=0
case "${1:-}" in
  --install) INSTALL=1 ;;
  '') ;;
  *) echo "Usage: bash build_wayvnc_deb.sh [--install]" >&2; exit 2 ;;
esac
if [[ "$EUID" -eq 0 ]]; then SUDO=(); else SUDO=(sudo); fi
if [[ "$INSTALL" -eq 1 ]]; then
  "${SUDO[@]}" env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    build-essential dpkg-dev meson ninja-build pkg-config curl ca-certificates patch \
    libdrm-dev libgbm-dev libpixman-1-dev libgnutls28-dev nettle-dev libgmp-dev libturbojpeg0-dev \
    libwayland-dev libxkbcommon-dev libjansson-dev zlib1g-dev
fi
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
prefix=/opt/subtract/wayvnc
export PKG_CONFIG_PATH="$work/stage$prefix/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
export LD_LIBRARY_PATH="$work/stage$prefix/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
for spec in aml:1.0.0 neatvnc:1.0.4 wayvnc:0.10.2; do
  project=${spec%:*}
  version=${spec#*:}
  curl -fsSL --retry 3 "https://github.com/any1/$project/archive/refs/tags/v$version.tar.gz" | tar xz -C "$work"
  if [[ "$project" == neatvnc ]]; then
    patch -d "$work/$project-$version" -p1 < "$resize_patch"
  fi
  options=()
  if [[ "$project" == neatvnc ]]; then
    options=(-Dh264=disabled -Dgbm=enabled -Djpeg=enabled -Dtls=enabled -Dnettle=enabled)
  elif [[ "$project" == wayvnc ]]; then
    options=(-Dscreencopy-dmabuf=enabled -Dpam=disabled)
  fi
  # System headers keep their actual paths; staged .pc files locate private deps.
  meson setup "$work/$project-build" "$work/$project-$version" --prefix="$prefix" \
    --libdir=lib --buildtype=release -Dc_link_args="-Wl,-rpath,$prefix/lib" "${options[@]}"
  ninja -C "$work/$project-build" -j2
  DESTDIR="$work/stage" meson install -C "$work/$project-build"
  # Future projects need the staging prefix; installed runtime paths stay in rpath.
  for pc in "$work/stage$prefix/lib/pkgconfig/"*.pc; do
    sed -i "s|^prefix=$prefix$|prefix=$work/stage$prefix|" "$pc"
  done
done
stage="$work/package"
mkdir -p "$stage/DEBIAN" "$stage$prefix/bin" "$stage$prefix/lib" "$stage/usr/share/doc/subtract-wayvnc"
install -m 0755 "$work/stage$prefix/bin/wayvnc" "$stage$prefix/bin/wayvnc"
cp -a "$work/stage$prefix/lib/"*.so* "$stage$prefix/lib/"
for spec in aml:1.0.0 neatvnc:1.0.4 wayvnc:0.10.2; do
  project=${spec%:*}; version=${spec#*:}
  for license in COPYING LICENSE; do
    if [[ -f "$work/$project-$version/$license" ]]; then
      cp "$work/$project-$version/$license" "$stage/usr/share/doc/subtract-wayvnc/$project-LICENSE"
      break
    fi
  done
done
arch=$(dpkg --print-architecture)
cat > "$stage/DEBIAN/control" <<EOF
Package: subtract-wayvnc
Version: 0.10.2-3
Section: graphics
Priority: optional
Architecture: $arch
Maintainer: Andrew <andrew@localhost>
Homepage: https://github.com/asomervell/subtract
Depends: libc6, libdrm2, libgbm1, libpixman-1-0, libwayland-client0, libxkbcommon0, libjansson4, zlib1g, libturbojpeg0 | libturbojpeg, libgnutls30t64, libnettle8t64, libhogweed6t64, libgmp10
Description: Private native Wayland VNC runtime for Subtract
 WayVNC 0.10.2, NeatVNC 1.0.4 and AML 1.0.0 under /opt/subtract/wayvnc.
 Does not replace distribution libraries. Listen on loopback behind SSH.
EOF
dist=${SUBTRACT_DIST_DIR:-"$HOME/.cache/subtract/wayvnc"}
mkdir -p "$dist"
deb="$dist/subtract-wayvnc_0.10.2-3_$arch.deb"
dpkg-deb --root-owner-group --build "$stage" "$deb"
if [[ "$INSTALL" -eq 1 ]]; then
  "${SUDO[@]}" env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends "$deb"
fi
echo "Built $deb"
