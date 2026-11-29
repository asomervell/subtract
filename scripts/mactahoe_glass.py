#!/usr/bin/env python3
"""
Generate Light & Dark translucent monochromatic Liquid Glass variants directly
from an installed MacTahoe icon theme (https://github.com/vinceliuice/MacTahoe-icon-theme),
and add Pop!_OS / COSMIC app symlinks so every COSMIC dock app uses MacTahoe icons.

Creates:
  - MacTahoe-Glass-Light : Translucent frosted light monochrome MacTahoe icons
  - MacTahoe-Glass-Dark  : Translucent smoked dark monochrome MacTahoe icons
"""

from __future__ import annotations

import base64
import os
import re
import shutil
import struct
import sys
import zlib
from pathlib import Path

# Pop!_OS / COSMIC / common dock app aliases missing from upstream MacTahoe
COSMIC_SYMLINKS: dict[str, str] = {
    "com.system76.CosmicFiles.svg": "file-manager.svg",
    "com.system76.CosmicTerm.svg": "terminal.svg",
    "com.system76.CosmicEdit.svg": "text-editor.svg",
    "com.system76.CosmicSettings.svg": "preferences-system.svg",
    "com.system76.CosmicStore.svg": "system-software-install.svg",
    "com.system76.CosmicAppLibrary.svg": "view-app-grid.svg",
    "com.system76.CosmicPanelAppButton.svg": "view-app-grid.svg",
    "com.system76.CosmicLauncher.svg": "view-app-grid.svg",
    "com.system76.CosmicAppletMinimize.svg": "minimizeall.svg",
    "com.system76.CosmicScreenshot.svg": "applets-screenshooter.svg",
    "com.system76.CosmicPlayer.svg": "video-player.svg",
    "com.system76.CosmicMonitor.svg": "utilities-system-monitor.svg",
    "com.system76.CosmicViewer.svg": "image-viewer.svg",
    "chatgpt.svg": "openai.svg",
    "dev.zed.Zed.svg": "zed.svg",
    "md.obsidian.Obsidian.svg": "obsidian.svg",
    "com.subtract.Settings.svg": "preferences-system.svg",
}

HEX_RE = re.compile(r"#([0-9a-fA-F]{6}|[0-9a-fA-F]{3})\b")
RGB_RE = re.compile(r"rgb\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*\)")
PNG_URI_RE = re.compile(r"data:image/png;base64,([A-Za-z0-9+/=\s]+)")


def _neutral_warm_rgb(lum: float) -> tuple[int, int, int]:
    """Map luminance 0..1 to Subtract's neutral architectural stone/paper ramp (zero blue/brown cast)."""
    lum = max(0.0, min(1.0, lum))
    # Subtle warm-neutral ramp: #141413 (20,20,19) -> #F8F7F3 (248,247,243)
    r = round(20 + lum * (248 - 20))
    g = round(20 + lum * (247 - 20))
    b = round(19 + lum * (243 - 19))
    return r, g, b


def map_rgb(r: int, g: int, b: int, mode: str) -> tuple[int, int, int]:
    """Remap an RGB color into Light or Dark monochromatic glass tones."""
    mx = max(r, g, b)
    mn = min(r, g, b)
    lum = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0
    sat = (mx - mn) / mx if mx > 0 else 0.0

    if mode == "light":
        # Frosted Light Glass: keep pure whites luminous, lift darks/colors into crisp graphite-to-pearl
        if lum >= 0.96 and sat < 0.08:
            return 255, 255, 255
        if lum <= 0.05 and sat < 0.08:
            return 24, 24, 23
        out_lum = 0.14 + 0.82 * (lum ** 0.82)
        return _neutral_warm_rgb(out_lum)

    # mode == "dark": Smoked Dark Architectural Stone Glass
    # Preserve pure-white specular glass rims & white emblems (#fff / #f6f5f0)
    if lum >= 0.96 and sat < 0.06:
        return 246, 245, 240
    # Very bright light-gray surfaces (e.g. light cards/backgrounds) -> smoked translucent charcoal
    if lum >= 0.78 and sat < 0.14:
        # Map 0.78..0.96 -> 0.24..0.14 (dark smoked glass)
        t = (lum - 0.78) / 0.18
        out_lum = 0.24 - 0.10 * t
        return _neutral_warm_rgb(out_lum)
    # Saturated colors -> restrained smoked stone to luminous silver depending on luminance
    if sat >= 0.15:
        out_lum = 0.16 + 0.56 * lum
        return _neutral_warm_rgb(out_lum)
    # Neutral mid/dark grays -> keep dark shadows grounded, lift midtones for dark-glass readability
    out_lum = 0.06 + 0.62 * lum
    return _neutral_warm_rgb(out_lum)


# ---------------------------------------------------------------------------
# Pure-Python RGBA/RGB PNG monochrome converter (zero Pillow dependency)
# ---------------------------------------------------------------------------

def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa = abs(p - a)
    pb = abs(p - b)
    pc = abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def _png_chunk(ctype: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(ctype + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + ctype + data + struct.pack(">I", crc)


def transform_png_bytes(data: bytes, mode: str) -> bytes:
    """Desaturate colored 8-bit RGB/RGBA PNGs inside SVGs; leave neutral shadow PNGs untouched."""
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        return data
    pos = 8
    width = height = bit_depth = color_type = 0
    idat_parts: list[bytes] = []
    while pos + 8 <= len(data):
        length = struct.unpack(">I", data[pos : pos + 4])[0]
        ctype = data[pos + 4 : pos + 8]
        cdata = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            width, height, bit_depth, color_type, comp, filt, interlace = struct.unpack(">IIBBBBB", cdata)
            if bit_depth != 8 or color_type not in (2, 6) or comp != 0 or filt != 0 or interlace != 0:
                return data
        elif ctype == b"IDAT":
            idat_parts.append(cdata)
        elif ctype == b"IEND":
            break

    if width == 0 or height == 0 or not idat_parts:
        return data

    bpp = 4 if color_type == 6 else 3
    stride = width * bpp
    raw = zlib.decompress(b"".join(idat_parts))
    if len(raw) != height * (stride + 1):
        return data

    # Unfilter scanlines
    rows = [bytearray(stride) for _ in range(height)]
    for y in range(height):
        ftype = raw[y * (stride + 1)]
        src = raw[y * (stride + 1) + 1 : (y + 1) * (stride + 1)]
        cur = rows[y]
        prev = rows[y - 1] if y > 0 else bytes(stride)
        if ftype == 0:
            cur[:] = src
        elif ftype == 1:
            for i in range(stride):
                cur[i] = (src[i] + (cur[i - bpp] if i >= bpp else 0)) & 0xFF
        elif ftype == 2:
            for i in range(stride):
                cur[i] = (src[i] + prev[i]) & 0xFF
        elif ftype == 3:
            for i in range(stride):
                left = cur[i - bpp] if i >= bpp else 0
                cur[i] = (src[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif ftype == 4:
            for i in range(stride):
                left = cur[i - bpp] if i >= bpp else 0
                up = prev[i]
                up_left = prev[i - bpp] if i >= bpp else 0
                cur[i] = (src[i] + _paeth(left, up, up_left)) & 0xFF
        else:
            return data

    # Skip pure black/grayscale shadow PNGs (no visible color saturation)
    has_color = False
    for y in range(0, height, max(1, height // 16)):
        row = rows[y]
        for x in range(0, stride, bpp * max(1, width // 16)):
            a = row[x + 3] if bpp == 4 else 255
            if a > 12:
                r, g, b = row[x], row[x + 1], row[x + 2]
                if max(r, g, b) - min(r, g, b) > 10:
                    has_color = True
                    break
        if has_color:
            break

    if not has_color:
        return data

    out_raw = bytearray()
    for y in range(height):
        row = rows[y]
        out_raw.append(0)
        for x in range(0, stride, bpp):
            r, g, b = row[x], row[x + 1], row[x + 2]
            if bpp == 4:
                a = row[x + 3]
                if a == 0:
                    out_raw.extend((0, 0, 0, 0))
                    continue
                nr, ng, nb = map_rgb(r, g, b, mode)
                out_raw.extend((nr, ng, nb, a))
            else:
                nr, ng, nb = map_rgb(r, g, b, mode)
                out_raw.extend((nr, ng, nb))

    ihdr = struct.pack(">IIBBBBB", width, height, 8, color_type, 0, 0, 0)
    idat = zlib.compress(bytes(out_raw), level=6)
    return b"\x89PNG\r\n\x1a\n" + _png_chunk(b"IHDR", ihdr) + _png_chunk(b"IDAT", idat) + _png_chunk(b"IEND", b"")


SVG_OPEN_RE = re.compile(r"<svg\b[^>]*>", re.S)
VIEWBOX_RE = re.compile(r'\bviewBox="([^"]+)"')
WIDTH_64_RE = re.compile(r'\bwidth="64(?:px)?"')
HEIGHT_64_RE = re.compile(r'\bheight="64(?:px)?"')


def tighten_app_icon_viewbox(svg: str) -> str:
    """Trim excess outer drop-shadow canvas padding on standard 64x64 MacTahoe squircles.

    MacTahoe app icons draw a 56x56 squircle inside a 64x64 canvas (4px transparent margin
    on each side). Cropping 3px per edge keeps 1px of anti-alias/shadow room while making
    dock icons ~10% larger visually and tightening the gap between adjacent dock icons.
    """
    m = SVG_OPEN_RE.search(svg)
    if not m:
        return svg
    tag = m.group(0)
    vb_m = VIEWBOX_RE.search(tag)
    if vb_m:
        vb = " ".join(vb_m.group(1).strip().split())
        if vb in ("0 0 64 64", "0 0 64.0 64.0"):
            new_tag = tag[: vb_m.start()] + 'viewBox="3 3 58 58"' + tag[vb_m.end() :]
        elif vb.startswith("0 0 16.933"):
            new_tag = tag[: vb_m.start()] + 'viewBox="0.794 0.794 15.345 15.345"' + tag[vb_m.end() :]
        else:
            return svg
    elif WIDTH_64_RE.search(tag) and HEIGHT_64_RE.search(tag):
        new_tag = tag[:-1] + ' viewBox="3 3 58 58">'
    else:
        return svg
    return svg[: m.start()] + new_tag + svg[m.end() :]


def transform_svg_text(svg: str, mode: str, tighten_bounds: bool = False) -> str:
    """Convert a MacTahoe SVG into a Light or Dark translucent monochromatic glass SVG."""
    def repl_hex(match: re.Match[str]) -> str:
        h = match.group(1)
        if len(h) == 3:
            r, g, b = int(h[0] * 2, 16), int(h[1] * 2, 16), int(h[2] * 2, 16)
        else:
            r, g, b = int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)
        nr, ng, nb = map_rgb(r, g, b, mode)
        return f"#{nr:02x}{ng:02x}{nb:02x}"

    def repl_rgb(match: re.Match[str]) -> str:
        r, g, b = int(match.group(1)), int(match.group(2)), int(match.group(3))
        nr, ng, nb = map_rgb(r, g, b, mode)
        return f"rgb({nr},{ng},{nb})"

    def repl_png(match: re.Match[str]) -> str:
        b64 = re.sub(r"\s+", "", match.group(1))
        try:
            raw = base64.b64decode(b64)
            new_raw = transform_png_bytes(raw, mode)
            if new_raw is raw:
                return match.group(0)
            return "data:image/png;base64," + base64.b64encode(new_raw).decode("ascii")
        except Exception:
            return match.group(0)

    out = HEX_RE.sub(repl_hex, svg)
    out = RGB_RE.sub(repl_rgb, out)
    if "data:image/png;base64," in out:
        out = PNG_URI_RE.sub(repl_png, out)

    # Apply subtle Liquid Glass translucency to the icon canvas
    glass_opacity = "0.84" if mode == "light" else "0.86"
    # Wrap graphic elements after </defs> (or right inside <svg ...>) with a translucent group
    if "</defs>" in out:
        out = out.replace("</defs>", f'</defs><g opacity="{glass_opacity}">', 1)
        idx = out.rfind("</svg>")
        if idx != -1:
            out = out[:idx] + "</g>" + out[idx:]
    else:
        m = re.search(r"<svg\b[^>]*>", out)
        if m:
            end = m.end()
            out = out[:end] + f'<g opacity="{glass_opacity}">' + out[end:]
            idx = out.rfind("</svg>")
            if idx != -1:
                out = out[:idx] + "</g>" + out[idx:]

    if tighten_bounds:
        out = tighten_app_icon_viewbox(out)

    return out


def ensure_cosmic_symlinks(mactahoe_dir: Path) -> int:
    apps_dir = mactahoe_dir / "apps" / "scalable"
    if not apps_dir.is_dir():
        return 0
    added = 0
    for alias, target in COSMIC_SYMLINKS.items():
        target_path = apps_dir / target
        alias_path = apps_dir / alias
        if target_path.exists() or target_path.is_symlink():
            if alias_path.exists() or alias_path.is_symlink():
                alias_path.unlink()
            os.symlink(target, alias_path)
            added += 1
    return added


def build_glass_variant(icons_root: Path, src_theme: Path, dest_name: str, mode: str, inherits: str) -> tuple[int, int]:
    dest_dir = icons_root / dest_name
    if dest_dir.exists():
        shutil.rmtree(dest_dir)
    dest_dir.mkdir(parents=True, exist_ok=True)

    index_content = f"""[Icon Theme]
Name={dest_name}
Comment=Subtract translucent {mode} monochromatic glass variant of MacTahoe icons
Inherits={inherits}
Example=file-manager
Directories=apps/scalable,places/scalable

[apps/scalable]
Context=Applications
Size=64
MinSize=16
MaxSize=512
Type=Scalable

[places/scalable]
Context=Places
Size=64
MinSize=16
MaxSize=512
Type=Scalable
"""
    (dest_dir / "index.theme").write_text(index_content, encoding="utf-8")

    files_written = 0
    links_written = 0

    for subdir in ("apps/scalable", "places/scalable"):
        src_sub = src_theme / subdir
        if not src_sub.is_dir():
            continue
        dst_sub = dest_dir / subdir
        dst_sub.mkdir(parents=True, exist_ok=True)

        for entry in os.scandir(src_sub):
            dst_path = dst_sub / entry.name
            if entry.is_symlink():
                os.symlink(os.readlink(entry.path), dst_path)
                links_written += 1
            elif entry.is_file() and entry.name.endswith(".svg"):
                svg_text = Path(entry.path).read_text(encoding="utf-8", errors="ignore")
                transformed = transform_svg_text(svg_text, mode, tighten_bounds=(subdir == "apps/scalable"))
                dst_path.write_text(transformed, encoding="utf-8")
                files_written += 1

    # Install canonical Subtract solid thick dash & distributor emblems into the glass variant
    apps_out = dest_dir / "apps" / "scalable"
    apps_out.mkdir(parents=True, exist_ok=True)
    dash_fg = "#F6F5F0" if mode == "dark" else "#181817"
    dash_sym = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16">\n'
        '  <rect x="1.5" y="6.75" width="13" height="2.5" rx="0.85" fill="#181817"/>\n'
        "</svg>\n"
    )
    dash_full = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">\n'
        f'  <rect x="6" y="27" width="52" height="10" rx="3.2" fill="{dash_fg}"/>\n'
        "</svg>\n"
    )
    emblem_bg, emblem_rim = ("#141413", "#3A3936") if mode == "dark" else ("#F7F6F2", "#D6D4CC")
    emblem_svg = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">\n'
        f'  <rect x="5" y="5" width="54" height="54" rx="15" fill="{emblem_bg}" stroke="{emblem_rim}" stroke-width="1.5"/>\n'
        f'  <rect x="16" y="28.9" width="32" height="6.2" rx="2.0" fill="{dash_fg}"/>\n'
        "</svg>\n"
    )
    (apps_out / "subtract-dash-symbolic.svg").write_text(dash_sym, encoding="utf-8")
    for name in (
        "com.system76.CosmicWorkspaces.svg",
        "com.system76.CosmicPanelWorkspacesButton.svg",
        "com.system76.CosmicAppletWorkspaces.svg",
    ):
        p = apps_out / name
        if p.exists() or p.is_symlink():
            p.unlink()
        p.write_text(dash_full, encoding="utf-8")
    for name in (
        "distributor-logo.svg",
        "distributor-logo-pop-os.svg",
        "distributor-logo-ubuntu.svg",
        "distributor-logo-subtract.svg",
    ):
        p = apps_out / name
        if p.exists() or p.is_symlink():
            p.unlink()
        p.write_text(emblem_svg, encoding="utf-8")

    return files_written, links_written


def main() -> None:
    if len(sys.argv) < 2:
        print("Usage: mactahoe_glass.py <icons_dir>", file=sys.stderr)
        sys.exit(1)

    icons_root = Path(sys.argv[1]).expanduser().resolve()
    src_theme = icons_root / "MacTahoe"
    if not src_theme.is_dir():
        print(f"Error: MacTahoe icon theme not found at {src_theme}", file=sys.stderr)
        sys.exit(1)

    linked = ensure_cosmic_symlinks(src_theme)
    print(f"Added {linked} Pop!_OS/COSMIC app symlinks to {src_theme}/apps/scalable")

    for name, mode, inherits in (
        ("MacTahoe-Glass-Light", "light", "MacTahoe-light,MacTahoe,Adwaita,Cosmic,hicolor"),
        ("MacTahoe-Glass-Dark", "dark", "MacTahoe-dark,MacTahoe,Adwaita,Cosmic,hicolor"),
    ):
        files_n, links_n = build_glass_variant(icons_root, src_theme, name, mode, inherits)
        print(f"Built {name}: {files_n} translucent monochrome SVGs + {links_n} symlinks")


if __name__ == "__main__":
    main()
