#!/usr/bin/env python3
"""
Subtract Branding Asset Generator — zero-dependency pure-Python builder for:
  1. Canonical Subtract solid thick dash (minus) icons (symbolic + light/dark + distributor-logo)
  2. Plymouth OS boot / loading / LUKS decryption theme (/usr/share/plymouth/themes/subtract)
  3. Login screen (cosmic-greeter) avatars & branded stone/paper backdrops
  4. Top-left COSMIC Workspaces button desktop override (Icon=subtract-dash-symbolic)

All PNGs are generated deterministically with analytic SDF anti-aliasing and pure stdlib
(struct + zlib) so `make build` and `make deb` require zero external image libraries.
"""

from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path
from typing import Any


# ---------------------------------------------------------------------------
# Pure-Python PNG encoder & analytic SDF rasterization primitives
# ---------------------------------------------------------------------------

def _png_chunk(chunk_type: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(chunk_type + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + chunk_type + data + struct.pack(">I", crc)


def write_rgba_png(path: Path, width: int, height: int, pixels: bytearray) -> None:
    """Write an 8-bit RGBA PNG from a flat width*height*4 bytearray."""
    path.parent.mkdir(parents=True, exist_ok=True)
    stride = width * 4
    raw = bytearray((stride + 1) * height)
    for y in range(height):
        dst = y * (stride + 1)
        raw[dst] = 0
        raw[dst + 1 : dst + 1 + stride] = pixels[y * stride : (y + 1) * stride]
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw), level=6)
    png = b"\x89PNG\r\n\x1a\n" + _png_chunk(b"IHDR", ihdr) + _png_chunk(b"IDAT", idat) + _png_chunk(b"IEND", b"")
    path.write_bytes(png)


def write_rgb_png(path: Path, width: int, height: int, pixels: bytearray) -> None:
    """Write an 8-bit RGB PNG from a flat width*height*3 bytearray."""
    path.parent.mkdir(parents=True, exist_ok=True)
    stride = width * 3
    raw = bytearray((stride + 1) * height)
    for y in range(height):
        dst = y * (stride + 1)
        raw[dst] = 0
        raw[dst + 1 : dst + 1 + stride] = pixels[y * stride : (y + 1) * stride]
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    idat = zlib.compress(bytes(raw), level=6)
    png = b"\x89PNG\r\n\x1a\n" + _png_chunk(b"IHDR", ihdr) + _png_chunk(b"IDAT", idat) + _png_chunk(b"IEND", b"")
    path.write_bytes(png)


def _clamp01(v: float) -> float:
    return 0.0 if v <= 0.0 else (1.0 if v >= 1.0 else v)


def _sdf_rounded_box(px: float, py: float, cx: float, cy: float, half_w: float, half_h: float, r: float) -> float:
    """Signed distance to an axis-aligned rounded rectangle (negative inside)."""
    qx = abs(px - cx) - (half_w - r)
    qy = abs(py - cy) - (half_h - r)
    dx = qx if qx > 0.0 else 0.0
    dy = qy if qy > 0.0 else 0.0
    return math.hypot(dx, dy) + min(max(qx, qy), 0.0) - r


def _sdf_circle(px: float, py: float, cx: float, cy: float, r: float) -> float:
    return math.hypot(px - cx, py - cy) - r


def _sdf_segment(px: float, py: float, ax: float, ay: float, bx: float, by: float) -> float:
    vx, vy = bx - ax, by - ay
    wx, wy = px - ax, py - ay
    denom = vx * vx + vy * vy
    t = 0.0 if denom <= 1e-9 else _clamp01((wx * vx + wy * vy) / denom)
    return math.hypot(px - (ax + vx * t), py - (ay + vy * t))


def _blend_pixel(buf: bytearray, idx: int, r: int, g: int, b: int, alpha: float) -> None:
    """Porter-Duff source-over composite onto an RGBA bytearray."""
    sa = _clamp01(alpha)
    if sa <= 0.0:
        return
    dr, dg, db, da = buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3] / 255.0
    out_a = sa + da * (1.0 - sa)
    if out_a <= 1e-6:
        return
    inv = (1.0 - sa) * da
    buf[idx] = round((r * sa + dr * inv) / out_a)
    buf[idx + 1] = round((g * sa + dg * inv) / out_a)
    buf[idx + 2] = round((b * sa + db * inv) / out_a)
    buf[idx + 3] = round(out_a * 255.0)


def _parse_rgb(hex_color: str) -> tuple[int, int, int]:
    c = hex_color.strip().lstrip("#")
    return int(c[0:2], 16), int(c[2:4], 16), int(c[4:6], 16)


# ---------------------------------------------------------------------------
# 1. Canonical Subtract Solid Thick Dash SVGs
# ---------------------------------------------------------------------------

def svg_dash_symbolic() -> str:
    """
    Canonical Subtract top-left symbolic icon: a pure, solid horizontal dash (minus).
    16x16 logical viewBox (32x32 on 2x Retina, 5.2:1 proportion). Uses fill tinted by
    libcosmic to #181817 in Paper Light mode and #F6F5F0 in Stone Dark mode automatically.
    """
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16">\n'
        '  <rect x="1.5" y="6.75" width="13" height="2.5" rx="0.85" fill="#181817"/>\n'
        "</svg>\n"
    )


def svg_dash_solid(color_hex: str) -> str:
    """Full-scale 64x64 pure solid Subtract dash (same 5.2:1 proportion)."""
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">\n'
        f'  <rect x="6" y="27" width="52" height="10" rx="3.2" fill="{color_hex}"/>\n'
        "</svg>\n"
    )


def svg_distributor_emblem(dark: bool = True) -> str:
    """64x64 Subtract OS distributor emblem: architectural stone/paper squircle + solid dash."""
    if dark:
        bg, rim, fg = "#141413", "#3A3936", "#F6F5F0"
    else:
        bg, rim, fg = "#F7F6F2", "#D6D4CC", "#181817"
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">\n'
        f'  <rect x="5" y="5" width="54" height="54" rx="15" fill="{bg}" stroke="{rim}" stroke-width="1.5"/>\n'
        f'  <rect x="16" y="28.9" width="32" height="6.2" rx="2.0" fill="{fg}"/>\n'
        "</svg>\n"
    )


def generate_icon_overrides(icons_dir: Path, apps_dir: Path) -> None:
    """
    Install canonical subtract-dash-symbolic.svg into hicolor and Subtract icon themes,
    plus the com.system76.CosmicWorkspaces.desktop override for the top-left panel button.
    """
    sym_svg = svg_dash_symbolic()
    emblem_dark = svg_distributor_emblem(dark=True)
    emblem_light = svg_distributor_emblem(dark=False)

    # hicolor symbolic + scalable icons (always found regardless of active icon theme)
    for rel in (
        "hicolor/scalable/apps/subtract-dash-symbolic.svg",
        "hicolor/scalable/actions/subtract-dash-symbolic.svg",
        "hicolor/scalable/apps/distributor-logo-subtract.svg",
    ):
        p = icons_dir / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(sym_svg if "symbolic" in rel else emblem_dark, encoding="utf-8")

    # Ensure Subtract-Glass-{Light,Dark,Color} also carry subtract-dash-symbolic & distributor-logo
    for theme_name, is_dark in (
        ("Subtract-Glass-Light", False),
        ("Subtract-Glass-Dark", True),
        ("Subtract-Glass-Color", True),
    ):
        tdir = icons_dir / theme_name / "scalable" / "apps"
        if tdir.is_dir():
            (tdir / "subtract-dash-symbolic.svg").write_text(sym_svg, encoding="utf-8")
            (tdir / "com.system76.CosmicWorkspaces.svg").write_text(
                svg_dash_solid("#F6F5F0" if is_dark else "#181817"), encoding="utf-8"
            )
            (tdir / "com.system76.CosmicPanelWorkspacesButton.svg").write_text(
                svg_dash_solid("#F6F5F0" if is_dark else "#181817"), encoding="utf-8"
            )
            emblem = emblem_dark if is_dark else emblem_light
            for dist_name in (
                "distributor-logo.svg",
                "distributor-logo-pop-os.svg",
                "distributor-logo-ubuntu.svg",
                "distributor-logo-subtract.svg",
            ):
                (tdir / dist_name).write_text(emblem, encoding="utf-8")

    # Top-left Workspaces button desktop override (used by `cosmic-panel-button com.system76.CosmicWorkspaces`)
    apps_dir.mkdir(parents=True, exist_ok=True)
    desktop = (
        "# Managed by subtract-apply\n"
        "[Desktop Entry]\n"
        "Name=Workspaces\n"
        "Comment=Open Subtract workspaces overview\n"
        "Type=Application\n"
        "Exec=cosmic-workspaces\n"
        "Terminal=false\n"
        "Categories=COSMIC;\n"
        "Keywords=COSMIC;Subtract;Workspaces;Overview;\n"
        "Icon=subtract-dash-symbolic\n"
        "StartupNotify=true\n"
        "NoDisplay=true\n"
    )
    (apps_dir / "com.system76.CosmicWorkspaces.desktop").write_text(desktop, encoding="utf-8")


# ---------------------------------------------------------------------------
# 2. Plymouth OS Boot / Loading / LUKS Theme (two-step)
# ---------------------------------------------------------------------------

def _render_dash_png(
    path: Path,
    width: int,
    height: int,
    bar_w: float,
    bar_h: float,
    radius: float,
    rgb: tuple[int, int, int],
    base_opacity: float = 1.0,
    sheen_phase: float | None = None,
) -> None:
    """Render an anti-aliased Subtract solid thick dash RGBA PNG."""
    cx, cy = width / 2.0, height / 2.0
    hw, hh = bar_w / 2.0, bar_h / 2.0
    buf = bytearray(width * height * 4)
    r0, g0, b0 = rgb

    # Precompute horizontal sheen multiplier along x if animating
    x_boost = [1.0] * width
    if sheen_phase is not None:
        # Smooth traveling light crest across the bar
        sweep_cx = (cx - hw - bar_w * 0.35) + (bar_w * 1.7) * sheen_phase
        sigma = bar_w * 0.28
        inv_2s2 = 1.0 / (2.0 * sigma * sigma)
        for x in range(width):
            dx = (x + 0.5) - sweep_cx
            x_boost[x] = math.exp(-(dx * dx) * inv_2s2)

    for y in range(height):
        py = y + 0.5
        row_off = y * width * 4
        for x in range(width):
            px = x + 0.5
            d = _sdf_rounded_box(px, py, cx, cy, hw, hh, radius)
            cov = _clamp01(0.5 - d)
            if cov <= 0.0:
                continue
            if sheen_phase is not None:
                # Subtle calm luminance & opacity swell as light glides through the solid bar
                boost = x_boost[x]
                a = _clamp01(base_opacity + (1.0 - base_opacity) * 0.55 * boost) * cov
                r = min(255, round(r0 + (255 - r0) * 0.35 * boost))
                g = min(255, round(g0 + (255 - g0) * 0.35 * boost))
                b = min(255, round(b0 + (255 - b0) * 0.35 * boost))
            else:
                a = base_opacity * cov
                r, g, b = r0, g0, b0
            idx = row_off + x * 4
            buf[idx] = r
            buf[idx + 1] = g
            buf[idx + 2] = b
            buf[idx + 3] = round(a * 255.0)
    write_rgba_png(path, width, height, buf)


def _render_entry_png(path: Path, width: int = 380, height: int = 48) -> None:
    """Sleek Subtract Stone rounded input pill for LUKS disk decryption prompt."""
    cx, cy = width / 2.0, height / 2.0
    hw, hh = (width - 4) / 2.0, (height - 4) / 2.0
    rad = 12.0
    buf = bytearray(width * height * 4)
    for y in range(height):
        py = y + 0.5
        for x in range(width):
            px = x + 0.5
            d = _sdf_rounded_box(px, py, cx, cy, hw, hh, rad)
            idx = (y * width + x) * 4
            fill_cov = _clamp01(0.5 - d)
            if fill_cov > 0.0:
                _blend_pixel(buf, idx, 30, 30, 28, fill_cov * 0.96)
            # Crisp 1.2px architectural hairline border (#3A3936)
            ring_cov = _clamp01(0.85 - abs(d + 0.5))
            if ring_cov > 0.0:
                _blend_pixel(buf, idx, 62, 60, 56, ring_cov * 0.92)
    write_rgba_png(path, width, height, buf)


def _render_lock_png(path: Path, size: int = 44) -> None:
    """Minimal monochrome architectural padlock icon in muted stone (#9C9A95)."""
    buf = bytearray(size * size * 4)
    r, g, b = 156, 154, 149
    cx = size / 2.0
    for y in range(size):
        py = y + 0.5
        for x in range(size):
            px = x + 0.5
            idx = (y * size + x) * 4
            # Shackle arch (upper semicircle + legs)
            sh_r = 7.5
            sh_cy = 16.5
            if py <= sh_cy:
                d_sh = abs(math.hypot(px - cx, py - sh_cy) - sh_r) - 1.5
            else:
                d_l = _sdf_segment(px, py, cx - sh_r, sh_cy, cx - sh_r, 21.0) - 1.5
                d_r = _sdf_segment(px, py, cx + sh_r, sh_cy, cx + sh_r, 21.0) - 1.5
                d_sh = min(d_l, d_r)
            # Lock body rounded rect
            d_body = _sdf_rounded_box(px, py, cx, 29.0, 11.5, 8.5, 3.0)
            # Keyhole cutout
            d_hole = min(
                _sdf_circle(px, py, cx, 27.8, 2.0),
                _sdf_segment(px, py, cx, 28.4, cx, 32.2) - 1.1,
            )
            cov_sh = _clamp01(0.5 - d_sh)
            cov_body = _clamp01(0.5 - d_body) * _clamp01(d_hole + 0.5)
            cov = max(cov_sh, cov_body)
            if cov > 0.0:
                _blend_pixel(buf, idx, r, g, b, cov * 0.92)
    write_rgba_png(path, size, size, buf)


def _render_bullet_png(path: Path, size: int = 12) -> None:
    """Crisp Paper Ink #F6F5F0 password dot."""
    buf = bytearray(size * size * 4)
    c = size / 2.0
    for y in range(size):
        for x in range(size):
            d = _sdf_circle(x + 0.5, y + 0.5, c, c, 3.6)
            cov = _clamp01(0.5 - d)
            if cov > 0.0:
                _blend_pixel(buf, (y * size + x) * 4, 246, 245, 240, cov)
    write_rgba_png(path, size, size, buf)


def _render_cursor_png(path: Path, width: int = 6, height: int = 22) -> None:
    buf = bytearray(width * height * 4)
    for y in range(height):
        for x in range(width):
            d = _sdf_rounded_box(x + 0.5, y + 0.5, width / 2.0, height / 2.0, 1.2, height / 2.0 - 1.5, 1.0)
            cov = _clamp01(0.5 - d)
            if cov > 0.0:
                _blend_pixel(buf, (y * width + x) * 4, 246, 245, 240, cov * 0.92)
    write_rgba_png(path, width, height, buf)


def _render_capslock_png(path: Path, size: int = 24) -> None:
    """Minimal monochrome up-arrow + bar for Caps Lock indicator."""
    buf = bytearray(size * size * 4)
    cx = size / 2.0
    for y in range(size):
        py = y + 0.5
        for x in range(size):
            px = x + 0.5
            d = min(
                _sdf_segment(px, py, cx, 4.5, cx - 6.0, 11.0) - 1.3,
                _sdf_segment(px, py, cx, 4.5, cx + 6.0, 11.0) - 1.3,
                _sdf_segment(px, py, cx, 5.5, cx, 15.5) - 1.3,
                _sdf_rounded_box(px, py, cx, 19.2, 5.5, 1.3, 0.9),
            )
            cov = _clamp01(0.5 - d)
            if cov > 0.0:
                _blend_pixel(buf, (y * size + x) * 4, 156, 154, 149, cov)
    write_rgba_png(path, size, size, buf)


def _render_return_png(path: Path, size: int = 28) -> None:
    """Minimal monochrome return/enter arrow."""
    buf = bytearray(size * size * 4)
    for y in range(size):
        py = y + 0.5
        for x in range(size):
            px = x + 0.5
            d = min(
                _sdf_segment(px, py, 20.5, 8.0, 20.5, 16.0) - 1.25,
                _sdf_segment(px, py, 20.5, 16.0, 8.5, 16.0) - 1.25,
                _sdf_segment(px, py, 8.5, 16.0, 13.0, 11.8) - 1.25,
                _sdf_segment(px, py, 8.5, 16.0, 13.0, 20.2) - 1.25,
            )
            cov = _clamp01(0.5 - d)
            if cov > 0.0:
                _blend_pixel(buf, (y * size + x) * 4, 156, 154, 149, cov)
    write_rgba_png(path, size, size, buf)


def _render_endcap_png(path: Path, width: int = 16, height: int = 48) -> None:
    """Transparent spacer endcap matching entry height."""
    write_rgba_png(path, width, height, bytearray(width * height * 4))


def generate_plymouth_theme(plymouth_dir: Path, cfg: dict[str, Any]) -> None:
    """Build the complete Subtract two-step Plymouth theme in `plymouth_dir`."""
    plymouth_dir.mkdir(parents=True, exist_ok=True)
    dark = cfg["dark"]
    bg_hex = dark["bg"].lstrip("#")  # 141413
    fg_rgb = _parse_rgb(dark["text"])  # F6F5F0
    muted_rgb = _parse_rgb(dark["text_muted"])  # 9C9A95
    prog_bg = dark["divider"].lstrip("#")  # 2C2B29
    prog_fg = dark["text"].lstrip("#")  # F6F5F0

    # 1. 60-frame smooth breathing + subtle light-glide animation of the solid dash
    #    144x40 canvas, 104x20 dash (exact 5.2:1 proportion matching the top-left panel icon)
    n_frames = 60
    for i in range(n_frames):
        t = i / n_frames
        # Smooth cosine breathing between 0.44 and 0.96 so the solid dash is always clear
        breath = 0.5 - 0.5 * math.cos(2.0 * math.pi * t)
        base_op = 0.44 + 0.50 * breath
        _render_dash_png(
            plymouth_dir / f"throbber-{i + 1:04d}.png",
            width=144,
            height=40,
            bar_w=104.0,
            bar_h=20.0,
            radius=6.0,
            rgb=fg_rgb,
            base_opacity=base_op,
            sheen_phase=t,
        )

    # 2. Static solid dash for LUKS unlock header & BGRT fallback (no text watermark)
    _render_dash_png(
        plymouth_dir / "header-image.png",
        width=200,
        height=64,
        bar_w=104.0,
        bar_h=20.0,
        radius=6.0,
        rgb=fg_rgb,
        base_opacity=1.0,
    )
    _render_dash_png(
        plymouth_dir / "bgrt-fallback.png",
        width=144,
        height=40,
        bar_w=104.0,
        bar_h=20.0,
        radius=6.0,
        rgb=fg_rgb,
        base_opacity=1.0,
    )

    # 3. LUKS decryption & update UI assets (pure icon-only boot, zero wordmark text)
    _render_lock_png(plymouth_dir / "lock.png")
    _render_entry_png(plymouth_dir / "entry.png")
    _render_bullet_png(plymouth_dir / "bullet.png")
    _render_cursor_png(plymouth_dir / "cursor.png")
    _render_capslock_png(plymouth_dir / "capslock.png")
    _render_return_png(plymouth_dir / "return.png")
    _render_endcap_png(plymouth_dir / "endcap.png")
    write_rgb_png(plymouth_dir / "progress_bar.png", 2, 4, bytearray(list(fg_rgb) * 8))

    # 4. Theme descriptor (.plymouth)
    plymouth_ini = f"""[Plymouth Theme]
Name=Subtract
Description=Minimal architectural boot, loading, and decryption screen for Subtract.
ModuleName=two-step

[two-step]
Font=Inter 12
TitleFont=Inter Medium 16
ImageDir=/usr/share/plymouth/themes/subtract
DialogHorizontalAlignment=.5
DialogVerticalAlignment=.56
TitleHorizontalAlignment=.5
TitleVerticalAlignment=.44
HorizontalAlignment=.5
VerticalAlignment=.5
Transition=none
TransitionDuration=0.0
BackgroundStartColor=0x{bg_hex}
BackgroundEndColor=0x{bg_hex}
ProgressBarBackgroundColor=0x{prog_bg}
ProgressBarForegroundColor=0x{prog_fg}
DialogClearsFirmwareBackground=true
MessageBelowAnimation=true
MessageBelowAnimationDistance=14
CursorAnimation=breath
CursorAnimationSpeed=7

[boot-up]
UseEndAnimation=false
UseFirmwareBackground=false

[shutdown]
UseEndAnimation=false
UseFirmwareBackground=false

[reboot]
UseEndAnimation=false
UseFirmwareBackground=false

[updates]
SuppressMessages=true
ProgressBarShowPercentComplete=true
UseProgressBar=true
Title=Installing Updates...
SubTitle=Do not turn off your computer

[system-upgrade]
SuppressMessages=true
ProgressBarShowPercentComplete=true
UseProgressBar=true
Title=Upgrading System...
SubTitle=Do not turn off your computer

[firmware-upgrade]
SuppressMessages=true
ProgressBarShowPercentComplete=true
UseProgressBar=true
Title=Upgrading Firmware...
SubTitle=Do not turn off your computer

[system-reset]
SuppressMessages=true
ProgressBarShowPercentComplete=true
UseProgressBar=true
Title=Resetting System...
SubTitle=Do not turn off your computer
"""
    (plymouth_dir / "subtract.plymouth").write_text(plymouth_ini, encoding="utf-8")


# ---------------------------------------------------------------------------
# 3. Login Screen (cosmic-greeter) Avatars & Branded Backdrops
# ---------------------------------------------------------------------------

def generate_avatar_png(path: Path, dark: bool, size: int = 512) -> None:
    """
    Generate a 512x512 Subtract avatar icon for cosmic-greeter's login & lock card:
    crisp circular stone/paper medallion with subtle hairline ring and the exact
    centered Subtract solid dash (5.2:1 proportion).
    """
    cx = cy = size / 2.0
    outer_r = size * 0.465
    bar_w = size * 0.46
    bar_h = bar_w / 5.2
    bar_r = bar_h * 0.30

    if dark:
        bg_top = (34, 34, 32)
        bg_bot = (20, 20, 19)
        ring = (70, 68, 64)
        fg = (246, 245, 240)
    else:
        bg_top = (252, 252, 250)
        bg_bot = (238, 237, 231)
        ring = (206, 204, 196)
        fg = (24, 24, 23)

    buf = bytearray(size * size * 4)
    for y in range(size):
        py = y + 0.5
        t = y / (size - 1)
        br = round(bg_top[0] + (bg_bot[0] - bg_top[0]) * t)
        bg = round(bg_top[1] + (bg_bot[1] - bg_top[1]) * t)
        bb = round(bg_top[2] + (bg_bot[2] - bg_top[2]) * t)
        row_off = y * size * 4
        for x in range(size):
            px = x + 0.5
            dc = _sdf_circle(px, py, cx, cy, outer_r)
            cov = _clamp01(0.5 - dc)
            if cov <= 0.0:
                continue
            idx = row_off + x * 4
            _blend_pixel(buf, idx, br, bg, bb, cov)
            # Subtle 3px inner hairline ring
            ring_cov = _clamp01(1.8 - abs(dc + 1.8)) * cov
            if ring_cov > 0.0:
                _blend_pixel(buf, idx, ring[0], ring[1], ring[2], ring_cov * 0.85)
            # Bold centered Subtract solid thick dash
            dd = _sdf_rounded_box(px, py, cx, cy, bar_w / 2.0, bar_h / 2.0, bar_r)
            dash_cov = _clamp01(0.5 - dd)
            if dash_cov > 0.0:
                _blend_pixel(buf, idx, fg[0], fg[1], fg[2], dash_cov)

    write_rgba_png(path, size, size, buf)


def stamp_branded_wallpaper(
    src_wallpaper: Path,
    out_path: Path,
    dark: bool,
    width: int = 1280,
    height: int = 800,
) -> None:
    """
    Create a Subtract-branded login/desktop wallpaper variant by compositing an
    understated solid thick dash + 'Subtract' wordmark at bottom-center (matching
    the Plymouth boot screen placement for a seamless boot -> login transition).
    """
    data = src_wallpaper.read_bytes()
    # Decode our own uncompressed-filter-0 RGB PNG from build_configs.py
    pos = 8
    idat_parts: list[bytes] = []
    w = h = 0
    while pos + 8 <= len(data):
        length = struct.unpack(">I", data[pos : pos + 4])[0]
        ctype = data[pos + 4 : pos + 8]
        cdata = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            w, h, _, _, _, _, _ = struct.unpack(">IIBBBBB", cdata)
        elif ctype == b"IDAT":
            idat_parts.append(cdata)
        elif ctype == b"IEND":
            break
    raw = zlib.decompress(b"".join(idat_parts))
    stride = w * 3
    pixels = bytearray(w * h * 3)
    for y in range(h):
        src_off = y * (stride + 1) + 1
        pixels[y * stride : (y + 1) * stride] = raw[src_off : src_off + stride]

    fg = (246, 245, 240) if dark else (24, 24, 23)

    # Pure icon-only solid dash centered quietly near bottom (zero text)
    cx = w / 2.0
    dash_cy = h * 0.88
    bar_w, bar_h, bar_r = 46.0, 8.8, 2.6
    dash_op = 0.82 if dark else 0.78
    y0, y1 = max(0, int(dash_cy - bar_h)), min(h, int(dash_cy + bar_h) + 1)
    x0, x1 = max(0, int(cx - bar_w)), min(w, int(cx + bar_w) + 1)
    for y in range(y0, y1):
        py = y + 0.5
        for x in range(x0, x1):
            d = _sdf_rounded_box(x + 0.5, py, cx, dash_cy, bar_w / 2.0, bar_h / 2.0, bar_r)
            a = _clamp01(0.5 - d) * dash_op
            if a <= 0.0:
                continue
            idx = (y * w + x) * 3
            inv = 1.0 - a
            pixels[idx] = round(fg[0] * a + pixels[idx] * inv)
            pixels[idx + 1] = round(fg[1] * a + pixels[idx + 1] * inv)
            pixels[idx + 2] = round(fg[2] * a + pixels[idx + 2] * inv)

    write_rgb_png(out_path, w, h, pixels)


def generate_all_branding(
    gen_dir: Path,
    cfg: dict[str, Any],
    paper_wp: Path,
    stone_wp: Path,
) -> None:
    """Generate all Subtract branding assets (icons, Plymouth theme, login avatars & backdrops)."""
    generate_icon_overrides(gen_dir / "icons", gen_dir / "applications")
    generate_plymouth_theme(gen_dir / "plymouth" / "subtract", cfg)

    branding_dir = gen_dir / "branding"
    branding_dir.mkdir(parents=True, exist_ok=True)
    generate_avatar_png(branding_dir / "subtract-avatar-stone.png", dark=True)
    generate_avatar_png(branding_dir / "subtract-avatar-paper.png", dark=False)

    # Branded login/lock backdrop variants matching the Plymouth boot watermark
    wallpapers_dir = gen_dir / "wallpapers"
    stamp_branded_wallpaper(stone_wp, wallpapers_dir / "subtract-stone-branded.png", dark=True)
    stamp_branded_wallpaper(paper_wp, wallpapers_dir / "subtract-paper-branded.png", dark=False)
