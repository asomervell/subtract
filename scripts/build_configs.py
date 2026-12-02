#!/usr/bin/env python3
"""
Subtract — Generate schema-exact COSMIC 1.11.0 (Pop!_OS 26.04) configuration
files, native COSMIC Theme Bundles, custom Layout preset, and an interactive
HTML color + icon preview from palette.json.
"""

from __future__ import annotations

import base64
import html
import json
import math
import shutil
import struct
import zlib
from pathlib import Path
from typing import Any

import build_branding
import build_icons

ROOT = Path(__file__).resolve().parent.parent
PALETTE_PATH = ROOT / "palette.json"
ASSETS_WALLPAPERS_DIR = ROOT / "assets" / "wallpapers"
GEN_DIR = ROOT / "generated"
COSMIC_DIR = GEN_DIR / "cosmic"
BUNDLES_DIR = GEN_DIR / "theme-bundles"
LAYOUT_DIR = GEN_DIR / "layout"
WALLPAPERS_DIR = GEN_DIR / "wallpapers"
ICONS_DIR = GEN_DIR / "icons"
GHOSTTY_DIR = GEN_DIR / "ghostty"
PREVIEW_PATH = ROOT / "preview.html"


# ---------------------------------------------------------------------------
# Minimalist Paper & Architectural Stone PNG Wallpaper Generator (zero deps)
# ---------------------------------------------------------------------------

def _png_chunk(chunk_type: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(chunk_type + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + chunk_type + data + struct.pack(">I", crc)


def generate_wallpaper_png(
    out_path: Path,
    c_tl: tuple[int, int, int],
    c_br: tuple[int, int, int],
    glow: tuple[int, int, int],
    grain_amp: int = 2,
    width: int = 1280,
    height: int = 800,
) -> None:
    """Create a serene, fine-grained cotton-paper or architectural-stone PNG."""
    out_path.parent.mkdir(parents=True, exist_ok=True)
    # Deterministic lightweight noise tile (64x64) for subtle matte paper grain
    tile_w, tile_h = 64, 64
    tile = []
    seed = 1337
    for _ in range(tile_h):
        row = []
        for _ in range(tile_w):
            seed = (seed * 1103515245 + 12345) & 0x7FFFFFFF
            # Triangular noise in [-grain_amp, +grain_amp]
            n = ((seed >> 16) & 255) / 255.0 - 0.5
            row.append(round(n * 2 * grain_amp))
        tile.append(row)

    # Precompute x-factors
    xs = [x / (width - 1) for x in range(width)]
    # Soft studio-light glow centered near upper-left (0.28, 0.24)
    gx_sq = [(u - 0.28) ** 2 for u in xs]

    raw = bytearray()
    for y in range(height):
        v = y / (height - 1)
        gy_sq = (v - 0.24) ** 2
        trow = tile[y & 63]
        raw.append(0)  # PNG filter type 0 (None)
        for x in range(width):
            u = xs[x]
            t = 0.55 * u + 0.45 * v
            d2 = gx_sq[x] + gy_sq
            g = math.exp(-d2 * 3.8) * 0.35
            noise = trow[x & 63]

            r = c_tl[0] + (c_br[0] - c_tl[0]) * t + (glow[0] - c_tl[0]) * g + noise
            gr = c_tl[1] + (c_br[1] - c_tl[1]) * t + (glow[1] - c_tl[1]) * g + noise
            b = c_tl[2] + (c_br[2] - c_tl[2]) * t + (glow[2] - c_tl[2]) * g + noise
            raw.append(0 if r < 0 else 255 if r > 255 else int(r))
            raw.append(0 if gr < 0 else 255 if gr > 255 else int(gr))
            raw.append(0 if b < 0 else 255 if b > 255 else int(b))

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    idat = zlib.compress(bytes(raw), level=6)
    png = b"\x89PNG\r\n\x1a\n" + _png_chunk(b"IHDR", ihdr) + _png_chunk(b"IDAT", idat) + _png_chunk(b"IEND", b"")
    out_path.write_bytes(png)


# ---------------------------------------------------------------------------
# Color utilities
# ---------------------------------------------------------------------------

def parse_hex(c: str) -> tuple[int, int, int, int]:
    c = c.strip().lstrip("#")
    if len(c) == 6:
        return int(c[0:2], 16), int(c[2:4], 16), int(c[4:6], 16), 255
    if len(c) == 8:
        return int(c[0:2], 16), int(c[2:4], 16), int(c[4:6], 16), int(c[6:8], 16)
    raise ValueError(f"Invalid hex color: {c}")


def fmt_hex(r: int, g: int, b: int, a: int = 255) -> str:
    r = max(0, min(255, round(r)))
    g = max(0, min(255, round(g)))
    b = max(0, min(255, round(b)))
    a = max(0, min(255, round(a)))
    return f"#{r:02X}{g:02X}{b:02X}{a:02X}"


def with_alpha(c: str, alpha_hex: str) -> str:
    r, g, b, _ = parse_hex(c)
    a = int(alpha_hex, 16)
    return fmt_hex(r, g, b, a)


def mix(c1: str, c2: str, t: float, alpha: int | None = None) -> str:
    r1, g1, b1, a1 = parse_hex(c1)
    r2, g2, b2, a2 = parse_hex(c2)
    r = r1 + (r2 - r1) * t
    g = g1 + (g2 - g1) * t
    b = b1 + (b2 - b1) * t
    a = alpha if alpha is not None else (a1 + (a2 - a1) * t)
    return fmt_hex(r, g, b, a)


def shift(c: str, delta: float, is_dark: bool, alpha: int | None = None) -> str:
    target = "#FFFFFF" if delta >= 0 else "#000000"
    return mix(c, target, abs(delta), alpha=alpha)


def write_text(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")


# ---------------------------------------------------------------------------
# RON formatting helpers
# ---------------------------------------------------------------------------

def ron_opt_int(val: int | None) -> str:
    return "None" if val is None else f"Some({val})"


def ron_str_list(items: list[str]) -> str:
    inner = ", ".join(f'"{x}"' for x in items)
    return f"[{inner}]"


def ron_component(
    base: str,
    hover: str,
    pressed: str,
    selected: str,
    selected_text: str,
    focus: str,
    divider: str,
    on: str,
    disabled: str,
    on_disabled: str,
    border: str,
    disabled_border: str,
    indent: str = "",
) -> str:
    i = indent
    i2 = indent + "    "
    return (
        f"(\n"
        f'{i2}base: "{base}",\n'
        f'{i2}hover: "{hover}",\n'
        f'{i2}pressed: "{pressed}",\n'
        f'{i2}selected: "{selected}",\n'
        f'{i2}selected_text: "{selected_text}",\n'
        f'{i2}focus: "{focus}",\n'
        f'{i2}divider: "{divider}",\n'
        f'{i2}on: "{on}",\n'
        f'{i2}disabled: "{disabled}",\n'
        f'{i2}on_disabled: "{on_disabled}",\n'
        f'{i2}border: "{border}",\n'
        f'{i2}disabled_border: "{disabled_border}",\n'
        f"{i})"
    )


def ron_container(
    base: str,
    comp_base: str,
    comp_hover: str,
    comp_pressed: str,
    accent: str,
    text: str,
    border: str,
    divider: str,
    small_widget: str,
    is_dark: bool,
    disabled_alpha: str = "80",
    indent: str = "",
) -> str:
    i = indent
    i2 = indent + "    "
    comp_div = "#FFFFFF20" if is_dark else "#00000018"
    comp = ron_component(
        base=comp_base,
        hover=comp_hover,
        pressed=comp_pressed,
        selected=comp_hover,
        selected_text=accent,
        focus=accent,
        divider=comp_div,
        on=text,
        disabled=with_alpha(comp_base, disabled_alpha),
        on_disabled=with_alpha(text, "A6"),
        border=border,
        disabled_border=with_alpha(border, "80"),
        indent=i2,
    )
    return (
        f"(\n"
        f'{i2}base: "{base}",\n'
        f"{i2}component: {comp},\n"
        f'{i2}divider: "{divider}",\n'
        f'{i2}on: "{text}",\n'
        f'{i2}small_widget: "{small_widget}",\n'
        f"{i})"
    )


def ron_alpha_map(window_alpha: str, indent: str = "") -> str:
    i = indent
    i2 = indent + "    "
    # COSMIC Terminal draws its pane from the alpha map for our High2 preset.
    window_opacity = int(window_alpha, 16) / 255
    return (
        f"(\n"
        f"{i2}extremely_low: 0.9,\n"
        f"{i2}extremely_low_2: 0.87692,\n"
        f"{i2}very_low: 0.85385,\n"
        f"{i2}very_low_2: 0.83076,\n"
        f"{i2}low: 0.80769,\n"
        f"{i2}low_2: 0.78461,\n"
        f"{i2}medium: 0.76154,\n"
        f"{i2}medium_2: 0.73846,\n"
        f"{i2}high: 0.71538,\n"
        f"{i2}high_2: {window_opacity:.5f},\n"
        f"{i2}very_high: 0.66023,\n"
        f"{i2}very_high_2: 0.64615,\n"
        f"{i2}extremely_high: 0.62308,\n"
        f"{i2}extremely_high_2: 0.6,\n"
        f"{i})"
    )


def ron_spacing(sp: dict[str, int], indent: str = "") -> str:
    i = indent
    i2 = indent + "    "
    keys = [
        "space_none",
        "space_xxxs",
        "space_xxs",
        "space_xs",
        "space_s",
        "space_m",
        "space_l",
        "space_xl",
        "space_xxl",
        "space_xxxl",
    ]
    lines = [f"{i2}{k}: {sp[k]}," for k in keys]
    return "(\n" + "\n".join(lines) + f"\n{i})"


def ron_corner_radii(cr: dict[str, float], indent: str = "") -> str:
    i = indent
    i2 = indent + "    "
    keys = ["radius_0", "radius_xs", "radius_s", "radius_m", "radius_l", "radius_xl"]
    lines = [f"{i2}{k}: ({cr[k]:.1f}, {cr[k]:.1f}, {cr[k]:.1f}, {cr[k]:.1f})," for k in keys]
    return "(\n" + "\n".join(lines) + f"\n{i})"


def ron_font(family: str, indent: str = "") -> str:
    i = indent
    i2 = indent + "    "
    return (
        f"(\n"
        f'{i2}family: "{family}",\n'
        f"{i2}weight: Normal,\n"
        f"{i2}stretch: Normal,\n"
        f"{i2}style: Normal,\n"
        f"{i})"
    )


def ron_palette(name: str, p: dict[str, str], brand_accents: dict[str, str], is_dark: bool, indent: str = "") -> str:
    i = indent
    i2 = indent + "    "
    bg = with_alpha(p["bg"], "FF")
    pri = with_alpha(p["primary"], "FF")
    acc = with_alpha(p["accent"], "FF")
    succ = with_alpha(p["success"], "FF")
    warn = with_alpha(p["warning"], "FF")
    dest = with_alpha(p["destructive"], "FF")
    info = with_alpha(brand_accents.get("info", p["accent"]), "FF")
    violet = with_alpha(brand_accents.get("violet", p["accent"]), "FF")
    fuchsia = with_alpha(brand_accents.get("fuchsia", p["destructive"]), "FF")

    if is_dark:
        # Pure architectural charcoal-stone + paper ink ramp (zero brown, zero blue)
        neutrals = [
            "#0A0A09FF",
            "#10100FFF",
            "#141413FF",
            "#1A1A19FF",
            "#232321FF",
            "#2C2B29FF",
            "#575652FF",
            "#787671FF",
            "#9C9A95FF",
            "#D8D6CEFF",
            "#F6F5F0FF",
        ]
    else:
        # Crisp cotton paper + charcoal ink ramp (zero brown, zero blue)
        neutrals = [
            "#FFFFFFFF",
            "#FCFCFAFF",
            "#F7F6F2FF",
            "#F0EFE9FF",
            "#E5E4DEFF",
            "#D6D4CCFF",
            "#A6A49DFF",
            "#73716CFF",
            "#444340FF",
            "#262523FF",
            "#181817FF",
        ]

    return (
        f"(\n"
        f'{i2}name: "{name}",\n'
        f'{i2}bright_red: "{dest}",\n'
        f'{i2}bright_green: "{succ}",\n'
        f'{i2}bright_orange: "{warn}",\n'
        f'{i2}gray_1: "{bg}",\n'
        f'{i2}gray_2: "{pri}",\n'
        + "".join(f'{i2}neutral_{idx}: "{col}",\n' for idx, col in enumerate(neutrals))
        + f'{i2}accent_blue: "{info}",\n'
        f'{i2}accent_indigo: "{violet}",\n'
        f'{i2}accent_purple: "{violet}",\n'
        f'{i2}accent_pink: "{fuchsia}",\n'
        f'{i2}accent_red: "{dest}",\n'
        f'{i2}accent_orange: "{warn}",\n'
        f'{i2}accent_yellow: "{warn}",\n'
        f'{i2}accent_green: "{succ}",\n'
        f'{i2}accent_warm_grey: "{with_alpha(p["text_muted"], "FF")}",\n'
        f'{i2}ext_warm_grey: "{with_alpha(p["text_muted"], "FF")}",\n'
        f'{i2}ext_orange: "{warn}",\n'
        f'{i2}ext_yellow: "{warn}",\n'
        f'{i2}ext_blue: "{info}",\n'
        f'{i2}ext_purple: "{violet}",\n'
        f'{i2}ext_pink: "{fuchsia}",\n'
        f'{i2}ext_indigo: "{acc}",\n'
        f"{i})"
    )


def build_theme_dict(cfg: dict[str, Any], is_dark: bool) -> dict[str, str]:
    mode_key = "dark" if is_dark else "light"
    p = cfg[mode_key]
    meta = cfg["meta"]
    name = meta["dark_theme_name"] if is_dark else meta["light_theme_name"]
    typo = cfg["typography"]
    frosted = cfg["frosted"]
    geom = cfg["geometry"]
    icon_theme = cfg["icons"][mode_key]

    bg = with_alpha(p["bg"], "FF")
    pri = with_alpha(p["primary"], "FF")
    sec = with_alpha(p["secondary"], "FF")
    comp = with_alpha(p["component"], "FF")
    text = with_alpha(p["text"], "FF")
    muted = with_alpha(p["text_muted"], "FF")
    divider = with_alpha(p["divider"], "FF")
    # Keep background.divider transparent so libcosmic does not draw a jagged 1px
    # outer border around floating windows (app/mod.rs paints Container::custom with bg_divider()).
    bg_divider = "#00000000"
    # In dark mode, use a delicate translucent dark-glass specular hairline instead of opaque white/grey.
    border = "#FFFFFF1A" if is_dark else with_alpha(p["border"], "FF")
    acc = with_alpha(p["accent"], "FF")
    acc_on = with_alpha(p["accent_on"], "FF")
    succ = with_alpha(p["success"], "FF")
    warn = with_alpha(p["warning"], "FF")
    dest = with_alpha(p["destructive"], "FF")
    shade = p["shade"]

    step = 0.09 if is_dark else -0.05
    step2 = 0.17 if is_dark else -0.11

    comp_hover = shift(comp, step, is_dark)
    comp_pressed = shift(comp, step2, is_dark)

    pri_comp = shift(pri, 0.06 if is_dark else -0.05, is_dark)
    pri_hover = shift(pri_comp, step, is_dark)
    pri_pressed = shift(pri_comp, step2, is_dark)

    sec_comp = shift(sec, 0.05 if is_dark else -0.04, is_dark)
    sec_hover = shift(sec_comp, step, is_dark)
    sec_pressed = shift(sec_comp, step2, is_dark)

    acc_hover = shift(acc, -0.10 if is_dark else 0.10, is_dark)
    acc_pressed = shift(acc, -0.24 if is_dark else 0.22, is_dark)

    succ_hover = shift(succ, -0.10 if is_dark else 0.10, is_dark)
    succ_pressed = shift(succ, -0.24 if is_dark else 0.22, is_dark)
    warn_hover = shift(warn, -0.10 if is_dark else 0.10, is_dark)
    warn_pressed = shift(warn, -0.24 if is_dark else 0.22, is_dark)
    dest_hover = shift(dest, -0.10 if is_dark else 0.10, is_dark)
    dest_pressed = shift(dest, -0.24 if is_dark else 0.22, is_dark)

    t_bg_a = frosted["transparent_bg_alpha"]
    t_comp_a = frosted["transparent_component_alpha"]

    small_w = with_alpha(pri, "40")
    small_w2 = with_alpha(sec, "40")

    def make_status(base_col: str, hov: str, prs: str, is_btn: bool = False) -> str:
        on_col = "#111214FF" if is_dark else "#FFFFFFFF"
        on_dis = with_alpha(on_col, "80") if is_btn else with_alpha(base_col, "80")
        div = "#030303FF" if is_dark else "#FFFFFFFF"
        return ron_component(
            base=base_col,
            hover=hov,
            pressed=prs,
            selected=hov,
            selected_text=acc,
            focus=acc,
            divider=div,
            on=on_col,
            disabled=base_col,
            on_disabled=on_dis,
            border=base_col,
            disabled_border=with_alpha(base_col, "80"),
        )

    btn_base = "#FFFFFF14" if is_dark else "#00000012"
    btn_hover = "#FFFFFF22" if is_dark else "#00000020"
    btn_pressed = "#FFFFFF2E" if is_dark else "#00000033"

    return {
        "name": f'"{name}"',
        "is_dark": "true" if is_dark else "false",
        "is_high_contrast": "false",
        "palette": ron_palette(name, p, cfg.get("brand_accents", {}), is_dark),
        "spacing": ron_spacing(geom["spacing"]),
        "corner_radii": ron_corner_radii(geom["corner_radii"]),
        "gaps": f"({geom['gaps'][0]}, {geom['gaps'][1]})",
        "active_hint": str(geom["active_hint_px"]),
        "window_hint": "None",
        "frosted": frosted["strength"],
        "frosted_windows": "true" if frosted["windows"] else "false",
        "frosted_system_interface": "true" if frosted["system_interface"] else "false",
        "frosted_panel": "true" if frosted["panel"] else "false",
        "frosted_applets": "true" if frosted["applets"] else "false",
        "frosted_maximized_apps": "true" if frosted["maximized_apps"] else "false",
        "alpha_map": ron_alpha_map(t_bg_a),
        "shade": f'"{shade}"',
        "accent_text": "None",
        "control_tint": "None",
        "text_tint": "None",
        "icon_theme": f'"{icon_theme}"',
        "cursor_theme": (
            f'Some("{cfg["cursors"][mode_key]}")'
            if cfg.get("cursors", {}).get(mode_key)
            else "None"
        ),
        "font": ron_font(typo["ui_font"]),
        "mono_font": ron_font(typo["mono_font"]),
        "background": ron_container(
            bg, comp, comp_hover, comp_pressed, acc, text, border, bg_divider, small_w, is_dark
        ),
        "primary": ron_container(
            pri, pri_comp, pri_hover, pri_pressed, acc, text, border, divider, small_w, is_dark
        ),
        "secondary": ron_container(
            sec, sec_comp, sec_hover, sec_pressed, acc, text, border, divider, small_w2, is_dark
        ),
        "transparent_background": ron_container(
            with_alpha(bg, t_bg_a),
            with_alpha(comp, t_comp_a),
            with_alpha(comp_hover, "C4"),
            with_alpha(comp_pressed, "CC"),
            acc,
            text,
            border,
            bg_divider,
            small_w,
            is_dark,
            disabled_alpha="5C",
        ),
        "transparent_primary": ron_container(
            with_alpha(pri, t_bg_a),
            with_alpha(pri_comp, "D6"),
            with_alpha(pri_hover, "DE"),
            with_alpha(pri_pressed, "E6"),
            acc,
            text,
            border,
            divider,
            small_w,
            is_dark,
        ),
        "transparent_secondary": ron_container(
            with_alpha(sec, t_bg_a),
            with_alpha(sec_comp, "E6"),
            with_alpha(sec_hover, "EC"),
            with_alpha(sec_pressed, "F2"),
            acc,
            text,
            border,
            divider,
            small_w2,
            is_dark,
        ),
        "button": ron_component(
            base=btn_base,
            hover=btn_hover,
            pressed=btn_pressed,
            selected=btn_hover,
            selected_text=acc,
            focus=acc,
            divider="#FFFFFF20" if is_dark else "#00000018",
            on=text,
            disabled="#FFFFFF0E" if is_dark else "#0000000A",
            on_disabled=with_alpha(text, "80"),
            border=border,
            disabled_border=with_alpha(border, "80"),
        ),
        "accent": ron_component(
            base=acc,
            hover=acc_hover,
            pressed=acc_pressed,
            selected=acc_hover,
            selected_text=acc,
            focus=acc,
            divider=acc_on,
            on=acc_on,
            disabled=acc,
            on_disabled=with_alpha(acc_on, "80"),
            border=acc,
            disabled_border=with_alpha(acc, "80"),
        ),
        "accent_button": ron_component(
            base=acc,
            hover=acc_hover,
            pressed=acc_pressed,
            selected=acc_hover,
            selected_text=acc,
            focus=acc,
            divider=acc_on,
            on=acc_on,
            disabled=acc,
            on_disabled=with_alpha(acc_on, "80"),
            border=acc,
            disabled_border=with_alpha(acc, "80"),
        ),
        "icon_button": ron_component(
            base="#00000000",
            hover=btn_base,
            pressed=btn_hover,
            selected=btn_base,
            selected_text=acc,
            focus=acc,
            divider=with_alpha(muted, "33"),
            on=muted,
            disabled="#00000000",
            on_disabled=with_alpha(muted, "80"),
            border=border,
            disabled_border=with_alpha(border, "80"),
        ),
        "link_button": ron_component(
            base="#00000000",
            hover="#00000000",
            pressed="#00000000",
            selected="#00000000",
            selected_text=acc,
            focus=acc,
            divider=with_alpha(acc, "33"),
            on=acc,
            disabled="#00000000",
            on_disabled=with_alpha(acc, "80"),
            border=border,
            disabled_border=with_alpha(border, "80"),
        ),
        "list_button": ron_component(
            base="#00000000",
            hover=btn_base,
            pressed=btn_hover,
            selected=btn_base,
            selected_text=acc,
            focus=acc,
            divider="#FFFFFF20" if is_dark else "#00000018",
            on=text,
            disabled="#00000000",
            on_disabled=with_alpha(text, "80"),
            border=border,
            disabled_border=with_alpha(border, "80"),
        ),
        "text_button": ron_component(
            base="#00000000",
            hover=btn_base,
            pressed=btn_hover,
            selected=btn_base,
            selected_text=acc,
            focus=acc,
            divider=with_alpha(acc, "33"),
            on=acc,
            disabled="#00000000",
            on_disabled=with_alpha(acc, "80"),
            border=border,
            disabled_border=with_alpha(border, "80"),
        ),
        "success": make_status(succ, succ_hover, succ_pressed, is_btn=False),
        "warning": make_status(warn, warn_hover, warn_pressed, is_btn=False),
        "destructive": make_status(dest, dest_hover, dest_pressed, is_btn=False),
        "success_button": make_status(succ, succ_hover, succ_pressed, is_btn=True),
        "warning_button": make_status(warn, warn_hover, warn_pressed, is_btn=True),
        "destructive_button": make_status(dest, dest_hover, dest_pressed, is_btn=True),
    }


def build_builder_dict(cfg: dict[str, Any], is_dark: bool) -> dict[str, str]:
    mode_key = "dark" if is_dark else "light"
    p = cfg[mode_key]
    meta = cfg["meta"]
    name = meta["dark_theme_name"] if is_dark else meta["light_theme_name"]
    typo = cfg["typography"]
    frosted = cfg["frosted"]
    geom = cfg["geometry"]
    icon_theme = cfg["icons"][mode_key]
    tag = "Dark" if is_dark else "Light"

    return {
        "palette": f"{tag}({ron_palette(name, p, cfg.get('brand_accents', {}), is_dark)})",
        "spacing": ron_spacing(geom["spacing"]),
        "corner_radii": ron_corner_radii(geom["corner_radii"]),
        "neutral_tint": "None",
        "bg_color": f'Some("{with_alpha(p["bg"], "FF")}")',
        "primary_container_bg": f'Some("{with_alpha(p["primary"], "FF")}")',
        "secondary_container_bg": f'Some("{with_alpha(p["secondary"], "FF")}")',
        "text_tint": f'Some("{with_alpha(p["text"], "FF")}")',
        "accent": f'Some("{with_alpha(p["accent"], "FF")}")',
        "success": f'Some("{with_alpha(p["success"], "FF")}")',
        "warning": f'Some("{with_alpha(p["warning"], "FF")}")',
        "destructive": f'Some("{with_alpha(p["destructive"], "FF")}")',
        "frosted": frosted["strength"],
        "gaps": f"({geom['gaps'][0]}, {geom['gaps'][1]})",
        "active_hint": str(geom["active_hint_px"]),
        "window_hint": "None",
        "frosted_windows": "true" if frosted["windows"] else "false",
        "frosted_system_interface": "true" if frosted["system_interface"] else "false",
        "frosted_panel": "true" if frosted["panel"] else "false",
        "frosted_applets": "true" if frosted["applets"] else "false",
        "frosted_maximized_apps": "true" if frosted["maximized_apps"] else "false",
        "alpha_map": ron_alpha_map(frosted["transparent_bg_alpha"]),
        "icon_theme": f'"{icon_theme}"',
        "cursor_theme": (
            f'Some("{cfg["cursors"][mode_key]}")'
            if cfg.get("cursors", {}).get(mode_key)
            else "None"
        ),
        "font": ron_font(typo["ui_font"]),
        "mono_font": ron_font(typo["mono_font"]),
    }


def ron_struct_from_dict(fields: dict[str, str], order: list[str]) -> str:
    lines = ["("]
    for k in order:
        val = fields[k]
        indented = val.replace("\n", "\n    ")
        lines.append(f"    {k}: {indented},")
    lines.append(")")
    return "\n".join(lines) + "\n"


def write_panel_configs(base_dir: Path, cfg: dict[str, Any], layout_mode: bool = False) -> None:
    write_text(base_dir / "com.system76.CosmicPanel/v1/entries", '["Panel", "Dock"]\n')

    panel = cfg["panel"]
    dock = cfg["dock"]

    def emit_entry(subdir: str, name: str, anchor: str, entry: dict[str, Any], has_wings: bool) -> None:
        d = base_dir / subdir / "v1"
        write_text(d / "name", f'"{name}"\n')
        write_text(d / "anchor", f"{anchor}\n")
        write_text(d / "anchor_gap", ("true\n" if entry["anchor_gap"] else "false\n"))
        write_text(d / "autohide", f'{entry["autohide"]}\n')
        write_text(
            d / "autohide_behavior",
            "(\n    wait_time: 1000,\n    transition_time: 180,\n    handle_size: 4,\n    unhide_delay: 150,\n)\n",
        )
        write_text(d / "autohover_delay_ms", "Some(400)\n")
        write_text(d / "background", f'{entry.get("background", "ThemeDefault")}\n')
        write_text(d / "exclusive_zone", "true\n")
        write_text(d / "expand_to_edges", ("true\n" if entry["expand_to_edges"] else "false\n"))
        write_text(d / "keyboard_interactivity", "OnDemand\n")
        write_text(d / "layer", "Top\n")
        write_text(d / "margin", f'{entry["margin"]}\n')
        write_text(d / "opacity", f'{entry["opacity"]:.2f}\n')
        if "border_width" in entry:
            write_text(d / "border_width", f'{entry["border_width"]:.1f}\n')
        write_text(d / "output", "All\n")
        write_text(d / "size", f'{entry["size"]}\n')
        write_text(d / "size_center", "None\n")
        write_text(d / "size_wings", "None\n")
        write_text(d / "spacing", f'{entry["spacing"]}\n')
        if "padding_overlap" in entry:
            write_text(d / "padding_overlap", f'{entry["padding_overlap"]:.1f}\n')

        br = entry.get("border_radius_override")
        pad = entry.get("padding_override")
        if layout_mode:
            write_text(d / "border_radius", f"{br if br is not None else 0}\n")
            write_text(d / "padding", f"{pad if pad is not None else 0}\n")
        else:
            write_text(d / "border_radius", f"{br if br is not None else 0}\n")
            write_text(d / "border_radius_override", f"{ron_opt_int(br)}\n")
            write_text(d / "padding", f"{pad if pad is not None else 0}\n")
            write_text(d / "padding_override", f"{ron_opt_int(pad)}\n")

        center = entry.get("plugins_center", [])
        write_text(d / "plugins_center", f"Some({ron_str_list(center)})\n" if center else "None\n")
        if has_wings:
            left = ron_str_list(entry.get("plugins_left", []))
            right = ron_str_list(entry.get("plugins_right", []))
            write_text(d / "plugins_wings", f"Some(({left}, {right}))\n")
        else:
            write_text(d / "plugins_wings", "None\n")

    emit_entry("com.system76.CosmicPanel.Panel", "Panel", "Top", panel, has_wings=True)
    emit_entry("com.system76.CosmicPanel.Dock", "Dock", "Bottom", dock, has_wings=False)

    # Render the top-left Workspaces button as the Subtract solid thick dash icon (no text)
    write_text(
        base_dir / "com.system76.CosmicPanelButton/v1/configs",
        '{\n'
        '    "Panel": (\n'
        '        force_presentation: Some(Icon),\n'
        '    ),\n'
        '    "Dock": (\n'
        '        force_presentation: Some(Icon),\n'
        '    ),\n'
        '}\n',
    )


# ---------------------------------------------------------------------------
# Icon preview collector
# ---------------------------------------------------------------------------

SAMPLE_ICONS = [
    ("Folder", ["folder.svg", "folder-documents.svg"]),
    ("Downloads", ["folder-download.svg", "folder-downloads.svg"]),
    ("Music", ["folder-music.svg"]),
    ("Pictures", ["folder-pictures.svg"]),
    ("Settings", ["preferences-system.svg", "preferences-desktop.svg", "applications-system.svg"]),
    ("Terminal", ["utilities-terminal.svg", "org.gnome.Terminal.svg"]),
    ("Files", ["system-file-manager.svg", "org.gnome.Nautilus.svg"]),
    ("Editor", ["accessories-text-editor.svg", "text-editor.svg"]),
    ("Browser", ["web-browser.svg", "internet-web-browser.svg", "firefox.svg"]),
]

CANDIDATE_THEMES = [
    ("MacTahoe-Glass-Light", "MacTahoe Light Glass — translucent monochromatic MacTahoe icons (default for Paper)"),
    ("MacTahoe-Glass-Dark", "MacTahoe Dark Glass — translucent smoked monochromatic MacTahoe icons (default for Stone)"),
    ("MacTahoe", "MacTahoe Color — full-color macOS Tahoe icons (vinceliuice/MacTahoe-icon-theme)"),
    ("MacTahoe-dark", "MacTahoe Dark — full-color icons with dark panel glyphs"),
    ("Subtract-Glass-Light", "Subtract Minimal Light Glass (built-in fallback)"),
    ("Subtract-Glass-Dark", "Subtract Minimal Dark Glass (built-in fallback)"),
    ("Cosmic", "Pop!_OS Stock Default"),
    ("Adwaita", "GNOME Clean Minimal (installed)"),
    ("elementary", "elementary OS — soft macOS-inspired polish (apt: elementary-icon-theme)"),
    ("Papirus-Dark", "Papirus Dark — flat, clean, wide app coverage (apt: papirus-icon-theme)"),
    ("Papirus", "Papirus Light (apt: papirus-icon-theme)"),
]


def find_icon_svg(theme_dir: Path, filenames: list[str]) -> Path | None:
    preferred_subdirs = [
        "scalable/places",
        "scalable/apps",
        "scalable/categories",
        "64x64/places",
        "64x64/apps",
        "48x48/places",
        "48x48/apps",
        "48x48/categories",
        "places/64",
        "places/48",
        "apps/64",
        "apps/48",
        "categories/48",
        "categories/32",
    ]
    for sub in preferred_subdirs:
        for fn in filenames:
            p = theme_dir / sub / fn
            if p.is_file():
                return p
    for fn in filenames:
        for match in theme_dir.rglob(fn):
            if match.is_file() and "symbolic" not in str(match) and "16" not in str(match):
                return match
    return None


def svg_data_uri(path: Path) -> str:
    data = path.read_bytes()
    b64 = base64.b64encode(data).decode("ascii")
    return f"data:image/svg+xml;base64,{b64}"


def image_data_uri(path: Path) -> str:
    ext = path.suffix.lower()
    mime = "image/jpeg" if ext in (".jpg", ".jpeg") else "image/png"
    return f"data:{mime};base64," + base64.b64encode(path.read_bytes()).decode("ascii")


def generate_preview_html(cfg: dict[str, Any], paper_wp: Path, stone_wp: Path) -> None:
    paper_uri = image_data_uri(paper_wp)
    stone_uri = image_data_uri(stone_wp)
    stone_branded_p = WALLPAPERS_DIR / "subtract-stone-branded.png"
    stone_branded_uri = (
        "data:image/png;base64," + base64.b64encode(stone_branded_p.read_bytes()).decode("ascii")
        if stone_branded_p.is_file()
        else stone_uri
    )
    ply_dash_p = GEN_DIR / "plymouth/subtract/throbber-0030.png"
    ply_dash_uri = (
        "data:image/png;base64," + base64.b64encode(ply_dash_p.read_bytes()).decode("ascii")
        if ply_dash_p.is_file()
        else ""
    )
    avatar_stone_p = GEN_DIR / "branding/subtract-avatar-stone.png"
    avatar_stone_uri = (
        "data:image/png;base64," + base64.b64encode(avatar_stone_p.read_bytes()).decode("ascii")
        if avatar_stone_p.is_file()
        else ""
    )
    icons_root = Path("/usr/share/icons")
    user_icons_root = Path.home() / ".local" / "share" / "icons"
    theme_cards = []
    for theme_name, desc in CANDIDATE_THEMES:
        if (user_icons_root / theme_name).is_dir():
            tdir = user_icons_root / theme_name
        elif (icons_root / theme_name).is_dir():
            tdir = icons_root / theme_name
        else:
            tdir = ICONS_DIR / theme_name
        if tdir.is_dir():
            cells = []
            for label, candidates in SAMPLE_ICONS:
                found = find_icon_svg(tdir, candidates)
                if found:
                    uri = svg_data_uri(found)
                    cells.append(
                        f'<div class="icon-cell"><img src="{uri}" alt="{html.escape(label)}" />'
                        f"<span>{html.escape(label)}</span></div>"
                    )
                else:
                    cells.append(
                        f'<div class="icon-cell missing"><div class="placeholder">—</div>'
                        f"<span>{html.escape(label)}</span></div>"
                    )
            theme_cards.append(
                f"""
                <div class="theme-row">
                  <div class="theme-head">
                    <div><strong>{html.escape(theme_name)}</strong> <span class="muted">{html.escape(desc)}</span></div>
                    <button class="pick-btn" onclick="selectIconTheme('{html.escape(theme_name)}')">Use this icon theme</button>
                  </div>
                  <div class="icon-grid">{"".join(cells)}</div>
                </div>"""
            )
        else:
            pkg = "papirus-icon-theme" if "Papirus" in theme_name else "elementary-icon-theme"
            theme_cards.append(
                f"""
                <div class="theme-row not-installed">
                  <div class="theme-head">
                    <div><strong>{html.escape(theme_name)}</strong> <span class="muted">{html.escape(desc)}</span></div>
                    <code>sudo apt install {pkg} && make build</code>
                  </div>
                </div>"""
            )

    palette_json_str = json.dumps(cfg, indent=2)

    page = f"""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Subtract — Palette, Glass &amp; Icon Preview</title>
  <style>
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      font-family: Inter, -apple-system, BlinkMacSystemFont, system-ui, sans-serif;
      background: #F4F3EE;
      color: #181817;
      padding: 28px;
      line-height: 1.5;
      -webkit-font-smoothing: antialiased;
    }}
    h1, h2 {{ margin: 0 0 10px; font-weight: 500; letter-spacing: -0.025em; }}
    .wrap {{ max-width: 1120px; margin: 0 auto; display: grid; gap: 26px; }}
    .card {{
      background: #FCFCFA;
      border: 1px solid #E5E4DE;
      border-radius: 14px;
      padding: 24px;
    }}
    .muted {{ color: #73716C; font-size: 0.9rem; }}
    .desktop-stage {{
      position: relative;
      height: 400px;
      border-radius: 14px;
      overflow: hidden;
      background-image: url("{paper_uri}");
      background-size: cover;
      background-position: center;
      display: flex;
      flex-direction: column;
      justify-content: space-between;
      border: 1px solid #DEDCD4;
    }}
    .desktop-stage.dark-stage {{
      background-image: url("{stone_uri}");
      border: 1px solid #2C2B29;
    }}
    .top-bar {{
      height: 28px;
      padding: 0 14px;
      display: flex;
      align-items: center;
      justify-content: space-between;
      font-size: 12px;
      font-weight: 500;
      backdrop-filter: blur(28px) saturate(145%);
      -webkit-backdrop-filter: blur(28px) saturate(145%);
      border-bottom: 1px solid rgba(255,255,255,0.07);
    }}
    .window-mock {{
      width: 480px;
      margin: auto;
      border-radius: 12px;
      overflow: hidden;
      backdrop-filter: blur(32px) saturate(145%);
      -webkit-backdrop-filter: blur(32px) saturate(145%);
      box-shadow: 0 28px 64px rgba(0,0,0,0.48);
      border: 1px solid rgba(255,255,255,0.11);
    }}
    .win-header {{
      height: 34px;
      padding: 0 14px;
      display: flex;
      align-items: center;
      justify-content: space-between;
      font-size: 12.5px;
      font-weight: 500;
      border-bottom: 1px solid rgba(255,255,255,0.08);
    }}
    .win-body {{
      padding: 18px;
      display: grid;
      gap: 12px;
    }}
    .btn-row {{ display: flex; gap: 8px; }}
    .mock-btn {{
      padding: 6px 13px;
      border-radius: 8px;
      font-size: 12.5px;
      font-weight: 500;
      border: 1px solid transparent;
      cursor: default;
    }}
    .dock-mock {{
      align-self: center;
      margin-bottom: 10px;
      padding: 7px 12px;
      border-radius: 16px;
      display: flex;
      gap: 10px;
      backdrop-filter: blur(32px) saturate(150%);
      -webkit-backdrop-filter: blur(32px) saturate(150%);
      border: 1px solid rgba(255,255,255,0.12);
      box-shadow: 0 12px 32px rgba(0,0,0,0.38);
    }}
    .dock-dot {{
      width: 32px;
      height: 32px;
      border-radius: 9px;
      background: rgba(255,255,255,0.14);
    }}
    .controls {{
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(175px, 1fr));
      gap: 10px;
      margin-top: 16px;
    }}
    .picker {{
      display: flex;
      align-items: center;
      justify-content: space-between;
      background: #F4F3EE;
      padding: 8px 11px;
      border-radius: 10px;
      border: 1px solid #E5E4DE;
      font-size: 12.5px;
    }}
    .picker input[type="color"] {{
      width: 34px;
      height: 24px;
      border: none;
      background: none;
      cursor: pointer;
    }}
    .mode-tabs {{ display: flex; gap: 8px; margin-bottom: 14px; flex-wrap: wrap; }}
    .tab, .pick-btn {{
      background: #F0EFE9;
      color: #181817;
      border: 1px solid #D6D4CC;
      padding: 6px 13px;
      border-radius: 8px;
      cursor: pointer;
      font-size: 13px;
      font-weight: 500;
    }}
    .tab.active {{ background: #181817; color: #F7F6F2; border-color: #181817; }}
    .theme-row {{
      padding: 15px;
      border-radius: 12px;
      background: #F7F6F2;
      border: 1px solid #E5E4DE;
      margin-top: 12px;
    }}
    .theme-row.not-installed {{ opacity: 0.72; }}
    .theme-head {{
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      margin-bottom: 10px;
      flex-wrap: wrap;
    }}
    .icon-grid {{
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(84px, 1fr));
      gap: 10px;
    }}
    .icon-cell {{
      display: flex;
      flex-direction: column;
      align-items: center;
      gap: 6px;
      padding: 10px 6px;
      border-radius: 9px;
      background: #FFFFFF;
      border: 1px solid #EAE9E3;
      font-size: 11.5px;
      color: #5C5A55;
    }}
    .icon-cell img {{ width: 38px; height: 38px; object-fit: contain; }}
    .placeholder {{ width: 38px; height: 38px; display: grid; place-items: center; color: #9C9A95; }}
    pre {{
      background: #F4F3EE;
      border: 1px solid #E5E4DE;
      border-radius: 12px;
      padding: 14px;
      overflow-x: auto;
      font-family: "JetBrains Mono", monospace;
      font-size: 12px;
      color: #181817;
    }}
  </style>
</head>
<body>
  <div class="wrap">
    <div class="card">
      <h1>Subtract — Translucent Glass &amp; Palette Playground</h1>
      <p class="muted">Minimal macOS-like polish, ultra-clean typography, pointer-first floating windows, distraction-free glass. Plug your own Dark / Light hex colors in below and copy the JSON back into <code>palette.json</code>.</p>
      <div class="mode-tabs">
        <button id="tab-light" class="tab active" onclick="setMode('light')">Subtract Paper (Light)</button>
        <button id="tab-dark" class="tab" onclick="setMode('dark')">Subtract Stone (Dark)</button>
        <button class="pick-btn" onclick="setAccentPreset('mono')">Accent: Monochrome Ink</button>
        <button class="pick-btn" onclick="setAccentPreset('orchid')">Accent: Electric Orchid (#8E51FF)</button>
      </div>
      <div class="desktop-stage" id="stage">
        <div class="top-bar" id="top-bar">
          <span title="Workspaces (Subtract)" style="display:inline-flex;align-items:center;"><svg width="16" height="16" viewBox="0 0 16 16" aria-label="Subtract"><rect x="1.5" y="6.75" width="13" height="2.5" rx="0.85" fill="currentColor"/></svg></span>
          <span></span>
          <span>Wi-Fi · Vol · 100% · Sat Nov 28 5:00 PM</span>
        </div>
        <div class="window-mock" id="win">
          <div class="win-header" id="win-header">
            <span>Files — Home</span>
            <span>─  □  ✕</span>
          </div>
          <div class="win-body">
            <div style="font-size:14px;font-weight:500;">Subtract</div>
            <div id="win-muted" style="font-size:12.5px;">Zero thick borders · Compact titlebar · Translucent frosted glass · Pointer-friendly floating defaults.</div>
            <div class="btn-row">
              <div class="mock-btn" id="btn-accent">Primary Action</div>
              <div class="mock-btn" id="btn-sec">Secondary</div>
            </div>
          </div>
        </div>
        <div class="dock-mock" id="dock">
          <div class="dock-dot"></div>
          <div class="dock-dot"></div>
          <div class="dock-dot"></div>
          <div class="dock-dot"></div>
          <div class="dock-dot"></div>
        </div>
      </div>
      <div class="controls" id="controls"></div>
    </div>

    <div class="card">
      <h2>Unified Subtract Branding — Boot, Load &amp; Login Screens</h2>
      <p class="muted">Icon-only solid dash emblem across the OS boot/load screen, <code>cosmic-greeter</code> login screen, and top-left desktop bar — zero text clutter.</p>
      <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(320px,1fr));gap:16px;margin-top:14px;">
        <div style="background:#141413;border:1px solid #2C2B29;border-radius:14px;height:260px;display:flex;align-items:center;justify-content:center;padding:22px;">
          <img src="{ply_dash_uri}" alt="Subtract loading dash" style="width:72px;height:20px;object-fit:contain;" />
        </div>
        <div style="background-image:url('{stone_branded_uri}');background-size:cover;background-position:center;border:1px solid #2C2B29;border-radius:14px;height:260px;display:flex;flex-direction:column;align-items:center;justify-content:center;padding:22px;position:relative;">
          <div style="display:flex;align-items:center;gap:24px;padding:18px 24px;border-radius:16px;background:rgba(26,26,25,0.72);backdrop-filter:blur(28px);-webkit-backdrop-filter:blur(28px);border:1px solid rgba(255,255,255,0.10);color:#F6F5F0;">
            <div>
              <div style="font-size:24px;font-weight:500;letter-spacing:-0.03em;">8:05 PM</div>
              <div style="font-size:11px;color:#9C9A95;">Sat, Nov 28</div>
            </div>
            <div style="display:flex;flex-direction:column;align-items:center;gap:6px;">
              <img src="{avatar_stone_uri}" alt="Subtract avatar" style="width:46px;height:46px;border-radius:999px;" />
              <div style="font-size:12px;font-weight:500;">Andrew</div>
              <div style="width:110px;height:22px;border-radius:7px;background:#292826;border:1px solid #3A3936;"></div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div class="card">
      <h2>Icon Theme Comparison</h2>
      <p class="muted">Real SVGs from <code>/usr/share/icons</code>. Install <code>elementary-icon-theme</code> or <code>papirus-icon-theme</code> (or install the Subtract <code>.deb</code>) and re-run <code>make build</code> to inspect them side-by-side here.</p>
      {"".join(theme_cards)}
    </div>

    <div class="card">
      <div style="display:flex;justify-content:space-between;align-items:center;gap:12px;">
        <h2>Palette Snippet (<code>palette.json</code>)</h2>
        <button class="pick-btn" onclick="copyPalette()">Copy JSON</button>
      </div>
      <pre id="json-out"></pre>
    </div>
  </div>

  <script>
    const cfg = {palette_json_str};
    let mode = 'light';
    const fields = [
      ['bg', 'Glass BG'],
      ['primary', 'Primary Surface'],
      ['secondary', 'Secondary Surface'],
      ['component', 'Control / Card'],
      ['text', 'Text'],
      ['text_muted', 'Muted Text'],
      ['accent', 'Accent'],
      ['accent_on', 'Text on Accent'],
      ['divider', 'Divider'],
      ['border', 'Border']
    ];

    function hexToRgba(hex, a) {{
      const h = hex.replace('#', '');
      const r = parseInt(h.slice(0,2), 16);
      const g = parseInt(h.slice(2,4), 16);
      const b = parseInt(h.slice(4,6), 16);
      return `rgba(${{r}}, ${{g}}, ${{b}}, ${{a}})`;
    }}

    function render() {{
      const p = cfg[mode];
      document.getElementById('tab-dark').classList.toggle('active', mode === 'dark');
      document.getElementById('tab-light').classList.toggle('active', mode === 'light');
      document.getElementById('stage').classList.toggle('dark-stage', mode === 'dark');
      const bar = document.getElementById('top-bar');
      bar.style.background = hexToRgba(p.bg, 0.68);
      bar.style.color = p.text;

      const win = document.getElementById('win');
      win.style.background = hexToRgba(p.bg, 0.68);
      win.style.color = p.text;
      win.style.borderColor = hexToRgba(p.border, 0.35);

      const hdr = document.getElementById('win-header');
      hdr.style.background = hexToRgba(p.primary, 0.72);
      hdr.style.borderBottomColor = p.divider;

      document.getElementById('win-muted').style.color = p.text_muted;

      const btnAcc = document.getElementById('btn-accent');
      btnAcc.style.background = p.accent;
      btnAcc.style.color = p.accent_on;

      const btnSec = document.getElementById('btn-sec');
      btnSec.style.background = hexToRgba(p.component, 0.80);
      btnSec.style.color = p.text;
      btnSec.style.borderColor = p.divider;

      const dock = document.getElementById('dock');
      dock.style.background = hexToRgba(p.bg, 0.66);
      dock.style.borderColor = hexToRgba(p.border, 0.35);

      const dots = document.querySelectorAll('.dock-dot');
      dots.forEach(d => d.style.background = mode === 'light' ? 'rgba(28,25,23,0.14)' : 'rgba(244,241,234,0.14)');

      const ctrl = document.getElementById('controls');
      ctrl.innerHTML = '';
      for (const [k, label] of fields) {{
        const div = document.createElement('label');
        div.className = 'picker';
        div.innerHTML = `<span>${{label}}<br><code style="color:#73716C">${{p[k]}}</code></span><input type="color" value="${{p[k].slice(0,7)}}" />`;
        div.querySelector('input').addEventListener('input', (e) => {{
          cfg[mode][k] = e.target.value.toUpperCase();
          render();
        }});
        ctrl.appendChild(div);
      }}
      document.getElementById('json-out').textContent = JSON.stringify({{
        icons: cfg.icons,
        dark: cfg.dark,
        light: cfg.light
      }}, null, 2);
    }}

    function setMode(m) {{ mode = m; render(); }}
    function setAccentPreset(kind) {{
      if (kind === 'orchid') {{
        cfg.dark.accent = '#8E51FF'; cfg.dark.accent_on = '#F6F5F0';
        cfg.light.accent = '#8E51FF'; cfg.light.accent_on = '#F7F6F2';
      }} else {{
        cfg.dark.accent = '#F6F5F0'; cfg.dark.accent_on = '#141413';
        cfg.light.accent = '#181817'; cfg.light.accent_on = '#F7F6F2';
      }}
      render();
    }}
    function selectIconTheme(name) {{
      cfg.icons.dark = name;
      cfg.icons.light = name;
      render();
    }}
    function copyPalette() {{
      navigator.clipboard.writeText(document.getElementById('json-out').textContent);
    }}
    render();
  </script>
</body>
</html>
"""
    write_text(PREVIEW_PATH, page)


# ---------------------------------------------------------------------------
# Main build pipeline
# ---------------------------------------------------------------------------

THEME_FIELD_ORDER = [
    "name",
    "background",
    "primary",
    "secondary",
    "transparent_background",
    "transparent_primary",
    "transparent_secondary",
    "button",
    "accent",
    "success",
    "destructive",
    "warning",
    "accent_button",
    "success_button",
    "destructive_button",
    "warning_button",
    "icon_button",
    "link_button",
    "list_button",
    "text_button",
    "palette",
    "spacing",
    "corner_radii",
    "is_dark",
    "is_high_contrast",
    "gaps",
    "active_hint",
    "window_hint",
    "frosted",
    "frosted_windows",
    "frosted_system_interface",
    "frosted_panel",
    "frosted_applets",
    "frosted_maximized_apps",
    "alpha_map",
    "shade",
    "accent_text",
    "control_tint",
    "text_tint",
    "icon_theme",
    "cursor_theme",
    "font",
    "mono_font",
]

BUILDER_FIELD_ORDER = [
    "palette",
    "spacing",
    "corner_radii",
    "neutral_tint",
    "bg_color",
    "primary_container_bg",
    "secondary_container_bg",
    "text_tint",
    "accent",
    "success",
    "warning",
    "destructive",
    "frosted",
    "gaps",
    "active_hint",
    "window_hint",
    "frosted_windows",
    "frosted_system_interface",
    "frosted_panel",
    "frosted_applets",
    "frosted_maximized_apps",
    "alpha_map",
    "icon_theme",
    "cursor_theme",
    "font",
    "mono_font",
]


def main() -> None:
    cfg = json.loads(PALETTE_PATH.read_text(encoding="utf-8"))

    if GEN_DIR.exists():
        shutil.rmtree(GEN_DIR)

    # 1. CosmicTheme.Mode
    mode = cfg["default_mode"]
    write_text(COSMIC_DIR / "com.system76.CosmicTheme.Mode/v1/is_dark", f"{str(mode['is_dark']).lower()}\n")
    write_text(COSMIC_DIR / "com.system76.CosmicTheme.Mode/v1/auto_switch", f"{str(mode['auto_switch']).lower()}\n")

    # 2. CosmicTheme.Dark & Light (v2) + Builders (v2) + Native Theme Bundles + Wallpapers
    for is_dark, mode_dir, slug in [
        (True, "Dark", "subtract-dark"),
        (False, "Light", "subtract-light"),
    ]:
        t_dict = build_theme_dict(cfg, is_dark=is_dark)
        b_dict = build_builder_dict(cfg, is_dark=is_dark)

        for k, v in t_dict.items():
            write_text(COSMIC_DIR / f"com.system76.CosmicTheme.{mode_dir}/v2/{k}", v + "\n")
        for k, v in b_dict.items():
            write_text(COSMIC_DIR / f"com.system76.CosmicTheme.{mode_dir}.Builder/v2/{k}", v + "\n")

        wp = cfg["dark" if is_dark else "light"]["wallpaper"]
        bg_ron = (
            "(\n"
            '    output: "all",\n'
            f'    source: Path("{wp}"),\n'
            "    filter_by_theme: false,\n"
            "    rotation_frequency: 3600,\n"
            "    transition_duration: 500,\n"
            "    filter_method: Lanczos,\n"
            "    scaling_mode: Zoom,\n"
            "    sampling_method: Alphanumeric,\n"
            ")\n"
        )
        write_text(COSMIC_DIR / f"com.system76.CosmicBackground.{mode_dir}/v1/all", bg_ron)
        write_text(COSMIC_DIR / f"com.system76.CosmicBackground.{mode_dir}/v1/same-on-all", "true\n")
        write_text(COSMIC_DIR / f"com.system76.CosmicBackground.{mode_dir}/v1/backgrounds", "[]\n")
        if is_dark == mode["is_dark"]:
            write_text(COSMIC_DIR / "com.system76.CosmicBackground/v1/all", bg_ron)
            write_text(COSMIC_DIR / "com.system76.CosmicBackground/v1/same-on-all", "true\n")
            write_text(COSMIC_DIR / "com.system76.CosmicBackground/v1/backgrounds", "[]\n")

        bundle_prefix = f"com.system76.CosmicThemeBundle.{slug}"
        write_text(BUNDLES_DIR / f"{bundle_prefix}.Package/v1/package_id", f'"{bundle_prefix}"\n')
        write_text(BUNDLES_DIR / f"{bundle_prefix}.Package/v1/version", f'"{cfg["meta"]["version"]}"\n')
        write_text(
            BUNDLES_DIR / f"{bundle_prefix}.Theme/v2/base",
            ron_struct_from_dict(t_dict, THEME_FIELD_ORDER),
        )
        write_text(
            BUNDLES_DIR / f"{bundle_prefix}.Builder/v2/base",
            ron_struct_from_dict(b_dict, BUILDER_FIELD_ORDER),
        )
        write_text(BUNDLES_DIR / f"{bundle_prefix}.Background/v1/all", bg_ron)

    # 3. CosmicComp (Pointer-first floating defaults + macOS-like touchpad)
    wm = cfg["window_management"]
    write_text(COSMIC_DIR / "com.system76.CosmicComp/v1/autotile", f"{str(wm['autotile']).lower()}\n")
    write_text(COSMIC_DIR / "com.system76.CosmicComp/v1/active_hint", f"{str(wm['active_hint']).lower()}\n")
    write_text(
        COSMIC_DIR / "com.system76.CosmicComp/v1/focus_follows_cursor",
        f"{str(wm['focus_follows_cursor']).lower()}\n",
    )
    write_text(
        COSMIC_DIR / "com.system76.CosmicComp/v1/cursor_follows_focus",
        f"{str(wm['cursor_follows_focus']).lower()}\n",
    )
    write_text(COSMIC_DIR / "com.system76.CosmicComp/v1/edge_snap_threshold", f"{wm['edge_snap_threshold']}\n")

    tp = cfg["touchpad"]
    click_m = "Some(Clickfinger)" if tp["clickfinger"] else "Some(ButtonAreas)"
    nat_s = "Some(true)" if tp["natural_scroll"] else "Some(false)"
    tap_e = "true" if tp["tap_to_click"] else "false"
    write_text(
        COSMIC_DIR / "com.system76.CosmicComp/v1/input_touchpad",
        f"(state:Enabled,click_method:{click_m},scroll_config:Some((method:Some(TwoFinger),natural_scroll:{nat_s},scroll_button:None,scroll_factor:None)),tap_config:Some((enabled:{tap_e},button_map:Some(LeftRightMiddle),drag:true,drag_lock:false)))\n",
    )

    # 4. CosmicTk (Compact titlebars, pointer-friendly min/max buttons, standard spacing)
    write_text(COSMIC_DIR / "com.system76.CosmicTk/v1/header_size", f"{wm['header_size']}\n")
    write_text(COSMIC_DIR / "com.system76.CosmicTk/v1/interface_density", f"{wm['interface_density']}\n")
    write_text(COSMIC_DIR / "com.system76.CosmicTk/v1/show_minimize", f"{str(wm['show_minimize']).lower()}\n")
    write_text(COSMIC_DIR / "com.system76.CosmicTk/v1/show_maximize", f"{str(wm['show_maximize']).lower()}\n")
    write_text(
        COSMIC_DIR / "com.system76.CosmicTk/v1/apply_theme_global",
        f"{str(wm['apply_theme_global']).lower()}\n",
    )

    # 5. Curated minimal Dock favorites
    favs = "[\n" + "".join(f'    "{app}",\n' for app in cfg["dock_favorites"]) + "]\n"
    write_text(COSMIC_DIR / "com.system76.CosmicAppList/v1/favorites", favs)

    # 6. Panel & Dock configs + Custom Layout preset
    write_panel_configs(COSMIC_DIR, cfg, layout_mode=False)

    layout_slug = cfg["meta"]["layout_id"]
    layout_root = LAYOUT_DIR / layout_slug
    write_text(
        layout_root / "layout.kdl",
        f'id 10\nname en="{cfg["meta"]["layout_name"]}"\n',
    )
    write_panel_configs(layout_root, cfg, layout_mode=True)
    stock_icon = Path("/usr/share/cosmic-layouts/top-panel-and-bottom-dock/icon.png")
    if stock_icon.is_file():
        shutil.copy2(stock_icon, layout_root / "icon.png")

    # 7. Bundle repo wallpapers (foggy-light.jpg / foggy-dark.jpg) & generate fallback matte PNGs
    WALLPAPERS_DIR.mkdir(parents=True, exist_ok=True)
    if ASSETS_WALLPAPERS_DIR.is_dir():
        for wp_src in sorted(ASSETS_WALLPAPERS_DIR.iterdir()):
            if wp_src.is_file():
                shutil.copy2(wp_src, WALLPAPERS_DIR / wp_src.name)

    paper_wp = WALLPAPERS_DIR / "subtract-paper.png"
    stone_wp = WALLPAPERS_DIR / "subtract-stone.png"
    generate_wallpaper_png(
        paper_wp,
        c_tl=(248, 247, 243),   # #F8F7F3 cotton paper
        c_br=(235, 233, 226),   # #EBE9E2 soft stone-paper
        glow=(253, 252, 249),   # airy gallery highlight
        grain_amp=2,
    )
    generate_wallpaper_png(
        stone_wp,
        c_tl=(29, 29, 27),      # #1D1D1B architectural stone
        c_br=(18, 18, 17),      # #121211 deep charcoal stone
        glow=(42, 41, 39),      # subtle neutral chalk sheen (zero brown)
        grain_amp=2,
    )

    preview_light_wp = WALLPAPERS_DIR / Path(cfg["light"]["wallpaper"]).name
    preview_dark_wp = WALLPAPERS_DIR / Path(cfg["dark"]["wallpaper"]).name
    if not preview_light_wp.is_file():
        preview_light_wp = paper_wp
    if not preview_dark_wp.is_file():
        preview_dark_wp = stone_wp

    # 7b. Generate Subtract Glass Light / Dark / Color icon themes
    build_icons.generate_all_icon_themes(ICONS_DIR)

    # 7b-2. Generate unified Subtract branding (solid thick dash icons, Plymouth load/LUKS theme, login avatars & backdrops)
    build_branding.generate_all_branding(GEN_DIR, cfg, paper_wp, stone_wp)

    # 7c. Generate Ghostty Subtract Paper & Stone themes + default config
    dark = cfg["dark"]
    light = cfg["light"]
    write_text(
        GHOSTTY_DIR / "themes/subtract-dark",
        (
            "# Subtract Stone (Dark)\n"
            f"background = {dark['bg']}\n"
            f"foreground = {dark['text']}\n\n"
            f"cursor-color = {dark['accent']}\n"
            f"cursor-text = {dark['accent_on']}\n\n"
            f"selection-background = {dark['divider']}\n"
            f"selection-foreground = {dark['text']}\n\n"
            f"palette = 0={dark['primary']}\n"
            "palette = 1=#E5535B\n"
            "palette = 2=#38B764\n"
            "palette = 3=#D99B4E\n"
            "palette = 4=#7B8FA1\n"
            "palette = 5=#A78BFA\n"
            "palette = 6=#6FA39C\n"
            f"palette = 7={light['border']}\n\n"
            f"palette = 8={light['text_muted']}\n"
            f"palette = 9={dark['destructive']}\n"
            "palette = 10=#4DD17A\n"
            "palette = 11=#E8B268\n"
            "palette = 12=#9FB0C3\n"
            "palette = 13=#C4B5FD\n"
            "palette = 14=#8EBDB7\n"
            f"palette = 15={dark['text']}\n"
        ),
    )
    write_text(
        GHOSTTY_DIR / "themes/subtract-light",
        (
            "# Subtract Paper (Light)\n"
            f"background = {light['bg']}\n"
            f"foreground = {light['text']}\n\n"
            f"cursor-color = {light['accent']}\n"
            f"cursor-text = {light['accent_on']}\n\n"
            f"selection-background = {light['divider']}\n"
            f"selection-foreground = {light['text']}\n\n"
            f"palette = 0={light['text']}\n"
            "palette = 1=#C92A33\n"
            "palette = 2=#1E7E45\n"
            "palette = 3=#9A671F\n"
            "palette = 4=#4A6075\n"
            "palette = 5=#6D3FD6\n"
            "palette = 6=#376E68\n"
            f"palette = 7={light['border']}\n\n"
            f"palette = 8={light['text_muted']}\n"
            "palette = 9=#E0313B\n"
            "palette = 10=#269955\n"
            "palette = 11=#B57C28\n"
            "palette = 12=#5C768F\n"
            "palette = 13=#8358E8\n"
            "palette = 14=#468780\n"
            f"palette = 15={light['primary']}\n"
        ),
    )
    write_text(
        GHOSTTY_DIR / "config.ghostty",
        (
            "# Managed by subtract-apply\n"
            "# Subtract theme (automatically tracks light Paper / dark Stone)\n"
            "theme = light:subtract-light,dark:subtract-dark\n\n"
            "# Seamless titlebar & subtle Subtract glass feel\n"
            "window-theme = ghostty\n"
            "gtk-toolbar-style = flat\n"
            "background-opacity = 0.92\n\n"
            "# Calm breathing room\n"
            "window-padding-x = 14\n"
            "window-padding-y = 12\n"
            "window-padding-balance = true\n"
        ),
    )

    # 8. Interactive visual preview
    generate_preview_html(cfg, preview_light_wp, preview_dark_wp)
    print(f"Generated Subtract COSMIC configs in {COSMIC_DIR}")
    print(f"Generated Subtract Theme Bundles in {BUNDLES_DIR}")
    print(f"Generated Subtract Layout preset in {layout_root}")
    print(f"Generated Subtract Wallpapers in {WALLPAPERS_DIR}")
    print(f"Generated Subtract Glass Icon Themes in {ICONS_DIR}")
    print(f"Generated Subtract Branding (Plymouth, Greeter, Dash Icons) in {GEN_DIR / 'plymouth'} & {GEN_DIR / 'branding'}")
    print(f"Generated Subtract Ghostty Themes in {GHOSTTY_DIR}")
    print(f"Generated interactive preview at {PREVIEW_PATH}")


if __name__ == "__main__":
    main()
