#!/usr/bin/env python3
"""
Generate schema-exact COSMIC 1.11.0 (Pop!_OS 26.04) configuration files,
native COSMIC Theme Bundles, custom Layout preset, and an interactive HTML
color + icon preview from palette.json.
"""

from __future__ import annotations

import base64
import html
import json
import os
import shutil
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
PALETTE_PATH = ROOT / "palette.json"
GEN_DIR = ROOT / "generated"
COSMIC_DIR = GEN_DIR / "cosmic"
BUNDLES_DIR = GEN_DIR / "theme-bundles"
LAYOUT_DIR = GEN_DIR / "layout"
PREVIEW_PATH = ROOT / "preview.html"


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
    """Shift lightness toward white (+delta) or black (-delta)."""
    target = "#FFFFFF" if delta >= 0 else "#000000"
    return mix(c, target, abs(delta), alpha=alpha)


def write_text(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")


# ---------------------------------------------------------------------------
# RON formatting helpers
# ---------------------------------------------------------------------------

def ron_opt_str(val: str | None) -> str:
    return "None" if val is None else f'Some("{val}")'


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
    comp_div = "#FFFFFF24" if is_dark else "#0000001F"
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


def ron_alpha_map(indent: str = "") -> str:
    i = indent
    i2 = indent + "    "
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
        f"{i2}high_2: 0.69231,\n"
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


def ron_palette(name: str, p: dict[str, str], is_dark: bool, indent: str = "") -> str:
    i = indent
    i2 = indent + "    "
    bg = with_alpha(p["bg"], "FF")
    pri = with_alpha(p["primary"], "FF")
    acc = with_alpha(p["accent"], "FF")
    succ = with_alpha(p["success"], "FF")
    warn = with_alpha(p["warning"], "FF")
    dest = with_alpha(p["destructive"], "FF")

    if is_dark:
        neutrals = [
            "#000000FF",
            "#090A0BFF",
            "#141517FF",
            "#25282CFF",
            "#3A3E45FF",
            "#545963FF",
            "#737884FF",
            "#969BA6FF",
            "#B9BDC6FF",
            "#DCDFE4FF",
            "#FFFFFFFF",
        ]
    else:
        neutrals = [
            "#FFFFFFFF",
            "#EAECEFFF",
            "#D3D7DDFF",
            "#B6BCC6FF",
            "#949BA7FF",
            "#717885FF",
            "#545A66FF",
            "#3B4049FF",
            "#24272EFF",
            "#111317FF",
            "#000000FF",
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
        + f'{i2}accent_blue: "{acc}",\n'
        f'{i2}accent_indigo: "{acc}",\n'
        f'{i2}accent_purple: "{acc}",\n'
        f'{i2}accent_pink: "{dest}",\n'
        f'{i2}accent_red: "{dest}",\n'
        f'{i2}accent_orange: "{warn}",\n'
        f'{i2}accent_yellow: "{warn}",\n'
        f'{i2}accent_green: "{succ}",\n'
        f'{i2}accent_warm_grey: "{with_alpha(p["text_muted"], "FF")}",\n'
        f'{i2}ext_warm_grey: "{with_alpha(p["text_muted"], "FF")}",\n'
        f'{i2}ext_orange: "{warn}",\n'
        f'{i2}ext_yellow: "{warn}",\n'
        f'{i2}ext_blue: "{acc}",\n'
        f'{i2}ext_purple: "{acc}",\n'
        f'{i2}ext_pink: "{dest}",\n'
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
    border = with_alpha(p["border"], "FF")
    acc = with_alpha(p["accent"], "FF")
    acc_on = with_alpha(p["accent_on"], "FF")
    succ = with_alpha(p["success"], "FF")
    warn = with_alpha(p["warning"], "FF")
    dest = with_alpha(p["destructive"], "FF")
    shade = p["shade"]

    step = 0.10 if is_dark else -0.06
    step2 = 0.18 if is_dark else -0.12

    comp_hover = shift(comp, step, is_dark)
    comp_pressed = shift(comp, step2, is_dark)

    pri_comp = shift(pri, 0.06 if is_dark else -0.05, is_dark)
    pri_hover = shift(pri_comp, step, is_dark)
    pri_pressed = shift(pri_comp, step2, is_dark)

    sec_comp = shift(sec, 0.05 if is_dark else -0.04, is_dark)
    sec_hover = shift(sec_comp, step, is_dark)
    sec_pressed = shift(sec_comp, step2, is_dark)

    acc_hover = shift(acc, -0.10 if is_dark else 0.10, is_dark)
    acc_pressed = shift(acc, -0.25 if is_dark else 0.22, is_dark)

    succ_hover = shift(succ, -0.10 if is_dark else 0.10, is_dark)
    succ_pressed = shift(succ, -0.25 if is_dark else 0.22, is_dark)
    warn_hover = shift(warn, -0.10 if is_dark else 0.10, is_dark)
    warn_pressed = shift(warn, -0.25 if is_dark else 0.22, is_dark)
    dest_hover = shift(dest, -0.10 if is_dark else 0.10, is_dark)
    dest_pressed = shift(dest, -0.25 if is_dark else 0.22, is_dark)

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

    btn_base = "#FFFFFF1F" if is_dark else "#00000014"
    btn_hover = "#FFFFFF33" if is_dark else "#00000024"
    btn_pressed = "#FFFFFF14" if is_dark else "#00000038"

    files: dict[str, str] = {
        "name": f'"{name}"',
        "is_dark": "true" if is_dark else "false",
        "is_high_contrast": "false",
        "palette": ron_palette(name, p, is_dark),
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
        "alpha_map": ron_alpha_map(),
        "shade": f'"{shade}"',
        "accent_text": "None",
        "control_tint": "None",
        "text_tint": "None",
        "icon_theme": f'"{icon_theme}"',
        "font": ron_font(typo["ui_font"]),
        "mono_font": ron_font(typo["mono_font"]),
        "background": ron_container(
            bg, comp, comp_hover, comp_pressed, acc, text, border, divider, small_w, is_dark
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
            with_alpha(comp_hover, "C8"),
            with_alpha(comp_pressed, "CE"),
            acc,
            text,
            border,
            with_alpha(divider, "CE"),
            small_w,
            is_dark,
            disabled_alpha="61",
        ),
        "transparent_primary": ron_container(
            with_alpha(pri, "D9"),
            with_alpha(pri_comp, "E0"),
            with_alpha(pri_hover, "E6"),
            with_alpha(pri_pressed, "EB"),
            acc,
            text,
            border,
            divider,
            small_w,
            is_dark,
        ),
        "transparent_secondary": ron_container(
            with_alpha(sec, "E6"),
            with_alpha(sec_comp, "EB"),
            with_alpha(sec_hover, "F0"),
            with_alpha(sec_pressed, "F5"),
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
            divider="#FFFFFF24" if is_dark else "#0000001F",
            on=text,
            disabled="#FFFFFF10" if is_dark else "#0000000A",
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
            divider="#FFFFFF24" if is_dark else "#0000001F",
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
    return files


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
        "palette": f"{tag}({ron_palette(name, p, is_dark)})",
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
        "alpha_map": ron_alpha_map(),
        "icon_theme": f'"{icon_theme}"',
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
        write_text(d / "background", "ThemeDefault\n")
        write_text(d / "exclusive_zone", "true\n")
        write_text(d / "expand_to_edges", ("true\n" if entry["expand_to_edges"] else "false\n"))
        write_text(d / "keyboard_interactivity", "OnDemand\n")
        write_text(d / "layer", "Top\n")
        write_text(d / "margin", f'{entry["margin"]}\n')
        write_text(d / "opacity", f'{entry["opacity"]:.2f}\n')
        write_text(d / "output", "All\n")
        write_text(d / "size", f'{entry["size"]}\n')
        write_text(d / "size_center", "None\n")
        write_text(d / "size_wings", "None\n")
        write_text(d / "spacing", f'{entry["spacing"]}\n')

        br = entry.get("border_radius_override")
        pad = entry.get("padding_override")
        if layout_mode:
            write_text(d / "border_radius", f"{br if br is not None else 0}\n")
            write_text(d / "padding", f"{pad if pad is not None else 0}\n")
        else:
            write_text(d / "border_radius_override", f"{ron_opt_int(br)}\n")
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
    ("Cosmic", "Pop!_OS Stock Default"),
    ("Adwaita", "GNOME Clean Minimal (installed)"),
    ("breeze-dark", "KDE Breeze Dark (installed)"),
    ("breeze", "KDE Breeze Light (installed)"),
    ("Pop", "Legacy Pop Icons (installed)"),
    ("Papirus-Dark", "Papirus Dark (via apt: papirus-icon-theme)"),
    ("Papirus", "Papirus Light (via apt: papirus-icon-theme)"),
    ("elementary", "elementary OS (via apt: elementary-icon-theme)"),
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


def generate_preview_html(cfg: dict[str, Any]) -> None:
    icon_rows = []
    icons_root = Path("/usr/share/icons")
    for theme_name, desc in CANDIDATE_THEMES:
        tdir = icons_root / theme_name
        installed = tdir.is_dir()
        cells = []
        if installed:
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
        icon_rows.append(
            {
                "name": theme_name,
                "desc": desc,
                "installed": installed,
                "cells_html": "".join(cells),
            }
        )

    theme_cards = []
    for row in icon_rows:
        if row["installed"]:
            theme_cards.append(
                f"""
                <div class="theme-row">
                  <div class="theme-head">
                    <div><strong>{html.escape(row["name"])}</strong> <span class="muted">{html.escape(row["desc"])}</span></div>
                    <button class="pick-btn" onclick="selectIconTheme('{html.escape(row["name"])}')">Use this icon theme</button>
                  </div>
                  <div class="icon-grid">{row["cells_html"]}</div>
                </div>"""
            )
        else:
            pkg = "papirus-icon-theme" if "Papirus" in row["name"] else "elementary-icon-theme"
            theme_cards.append(
                f"""
                <div class="theme-row not-installed">
                  <div class="theme-head">
                    <div><strong>{html.escape(row["name"])}</strong> <span class="muted">{html.escape(row["desc"])}</span></div>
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
  <title>clean-cosmic — Interactive Palette &amp; Icon Preview</title>
  <style>
    :root {{
      --bg: {cfg["dark"]["bg"]};
      --primary: {cfg["dark"]["primary"]};
      --secondary: {cfg["dark"]["secondary"]};
      --text: {cfg["dark"]["text"]};
      --muted: {cfg["dark"]["text_muted"]};
      --accent: {cfg["dark"]["accent"]};
      --accent-on: {cfg["dark"]["accent_on"]};
      --divider: {cfg["dark"]["divider"]};
    }}
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      font-family: Inter, system-ui, -apple-system, sans-serif;
      background: #0d0e10;
      color: #ededef;
      padding: 28px;
      line-height: 1.5;
    }}
    h1, h2, h3 {{ margin: 0 0 12px; font-weight: 600; letter-spacing: -0.02em; }}
    .wrap {{ max-width: 1120px; margin: 0 auto; display: grid; gap: 28px; }}
    .card {{
      background: #16181b;
      border: 1px solid #2a2d33;
      border-radius: 14px;
      padding: 22px;
    }}
    .muted {{ color: #9a9ea6; font-size: 0.9rem; }}
    .desktop-stage {{
      position: relative;
      height: 360px;
      border-radius: 14px;
      overflow: hidden;
      background:
        radial-gradient(circle at 20% 25%, #3d4856 0%, transparent 55%),
        radial-gradient(circle at 80% 70%, #2c313c 0%, transparent 50%),
        linear-gradient(135deg, #1b2028 0%, #0e1014 100%);
      display: flex;
      flex-direction: column;
      justify-content: space-between;
      border: 1px solid #2a2d33;
    }}
    .top-bar {{
      height: 28px;
      padding: 0 12px;
      display: flex;
      align-items: center;
      justify-content: space-between;
      font-size: 12px;
      backdrop-filter: blur(22px) saturate(135%);
      -webkit-backdrop-filter: blur(22px) saturate(135%);
      border-bottom: 1px solid rgba(255,255,255,0.06);
    }}
    .window-mock {{
      width: 460px;
      margin: auto;
      border-radius: 10px;
      overflow: hidden;
      backdrop-filter: blur(24px) saturate(135%);
      -webkit-backdrop-filter: blur(24px) saturate(135%);
      box-shadow: 0 22px 50px rgba(0,0,0,0.45);
      border: 1px solid rgba(255,255,255,0.09);
    }}
    .win-header {{
      height: 34px;
      padding: 0 12px;
      display: flex;
      align-items: center;
      justify-content: space-between;
      font-size: 12.5px;
      font-weight: 500;
      border-bottom: 1px solid var(--divider);
    }}
    .win-body {{
      padding: 16px;
      display: grid;
      gap: 12px;
    }}
    .btn-row {{ display: flex; gap: 8px; }}
    .mock-btn {{
      padding: 6px 12px;
      border-radius: 6px;
      font-size: 12.5px;
      border: 1px solid transparent;
      cursor: default;
    }}
    .dock-mock {{
      align-self: center;
      margin-bottom: 8px;
      padding: 6px 10px;
      border-radius: 14px;
      display: flex;
      gap: 10px;
      backdrop-filter: blur(24px) saturate(140%);
      -webkit-backdrop-filter: blur(24px) saturate(140%);
      border: 1px solid rgba(255,255,255,0.09);
    }}
    .dock-dot {{
      width: 30px;
      height: 30px;
      border-radius: 8px;
      background: rgba(255,255,255,0.12);
    }}
    .controls {{
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(175px, 1fr));
      gap: 12px;
      margin-top: 16px;
    }}
    .picker {{
      display: flex;
      align-items: center;
      justify-content: space-between;
      background: #1d2024;
      padding: 8px 10px;
      border-radius: 8px;
      border: 1px solid #2d3138;
      font-size: 12.5px;
    }}
    .picker input[type="color"] {{
      width: 34px;
      height: 24px;
      border: none;
      background: none;
      cursor: pointer;
    }}
    .mode-tabs {{ display: flex; gap: 8px; margin-bottom: 14px; }}
    .tab, .pick-btn {{
      background: #23272d;
      color: #ededef;
      border: 1px solid #343942;
      padding: 6px 12px;
      border-radius: 7px;
      cursor: pointer;
      font-size: 13px;
    }}
    .tab.active {{ background: #ededef; color: #111214; border-color: #ededef; }}
    .theme-row {{
      padding: 14px;
      border-radius: 10px;
      background: #1d2024;
      border: 1px solid #2b2f36;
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
      border-radius: 8px;
      background: rgba(255,255,255,0.03);
      font-size: 11.5px;
      color: #b7bcc5;
    }}
    .icon-cell img {{ width: 38px; height: 38px; object-fit: contain; }}
    .placeholder {{ width: 38px; height: 38px; display: grid; place-items: center; color: #555; }}
    pre {{
      background: #0f1114;
      border: 1px solid #262a31;
      border-radius: 10px;
      padding: 14px;
      overflow-x: auto;
      font-family: "JetBrains Mono", monospace;
      font-size: 12px;
    }}
  </style>
</head>
<body>
  <div class="wrap">
    <div class="card">
      <h1>clean-cosmic — Live Palette &amp; Frosted Glass Playground</h1>
      <p class="muted">Adjust your Dark / Light hex colors below to preview the frosted desktop feel, then copy the JSON block (or paste your hex colors into chat) to regenerate all COSMIC configs and rebuild the <code>.deb</code>.</p>
      <div class="mode-tabs">
        <button id="tab-dark" class="tab active" onclick="setMode('dark')">Dark Mode</button>
        <button id="tab-light" class="tab" onclick="setMode('light')">Light Mode</button>
      </div>
      <div class="desktop-stage" id="stage">
        <div class="top-bar" id="top-bar">
          <span>Workspaces</span>
          <span>Sat Nov 28 · 4:55 PM</span>
          <span>Wi-Fi · Vol · 100%</span>
        </div>
        <div class="window-mock" id="win">
          <div class="win-header" id="win-header">
            <span>Files — Home</span>
            <span>─  □  ✕</span>
          </div>
          <div class="win-body">
            <div style="font-size:13.5px;font-weight:500;">Floating, Frosted, Zero Clutter</div>
            <div id="win-muted" style="font-size:12.5px;">No thick active-window border. Compact headerbar. Inter + JetBrains Mono.</div>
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
      <h2>Icon Themes Comparison</h2>
      <p class="muted">Live SVGs loaded straight from <code>/usr/share/icons</code> on this machine. Click any installed theme to update the JSON snippet below, or install <code>papirus-icon-theme</code> / <code>elementary-icon-theme</code> via apt and re-run <code>make build</code> to preview them here too.</p>
      {"".join(theme_cards)}
    </div>

    <div class="card">
      <div style="display:flex;justify-content:space-between;align-items:center;gap:12px;">
        <h2>Current Palette Snippet (<code>palette.json</code>)</h2>
        <button class="pick-btn" onclick="copyPalette()">Copy JSON</button>
      </div>
      <pre id="json-out"></pre>
    </div>
  </div>

  <script>
    const cfg = {palette_json_str};
    let mode = 'dark';
    const fields = [
      ['bg', 'Window BG'],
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
      const bar = document.getElementById('top-bar');
      bar.style.background = hexToRgba(p.bg, 0.72);
      bar.style.color = p.text;

      const win = document.getElementById('win');
      win.style.background = hexToRgba(p.bg, 0.74);
      win.style.color = p.text;
      win.style.borderColor = hexToRgba(p.border, 0.35);

      const hdr = document.getElementById('win-header');
      hdr.style.background = hexToRgba(p.primary, 0.78);
      hdr.style.borderBottomColor = p.divider;

      document.getElementById('win-muted').style.color = p.text_muted;

      const btnAcc = document.getElementById('btn-accent');
      btnAcc.style.background = p.accent;
      btnAcc.style.color = p.accent_on;

      const btnSec = document.getElementById('btn-sec');
      btnSec.style.background = hexToRgba(p.component, 0.85);
      btnSec.style.color = p.text;
      btnSec.style.borderColor = p.divider;

      const dock = document.getElementById('dock');
      dock.style.background = hexToRgba(p.bg, 0.72);
      dock.style.borderColor = hexToRgba(p.border, 0.35);

      const ctrl = document.getElementById('controls');
      ctrl.innerHTML = '';
      for (const [k, label] of fields) {{
        const div = document.createElement('label');
        div.className = 'picker';
        div.innerHTML = `<span>${{label}}<br><code style="color:#8b909a">${{p[k]}}</code></span><input type="color" value="${{p[k].slice(0,7)}}" />`;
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

    # 2. CosmicTheme.Dark & Light (v2) + Builders (v2) + Native Theme Bundles
    for is_dark, mode_dir, slug in [
        (True, "Dark", "clean-dark"),
        (False, "Light", "clean-light"),
    ]:
        t_dict = build_theme_dict(cfg, is_dark=is_dark)
        b_dict = build_builder_dict(cfg, is_dark=is_dark)

        for k, v in t_dict.items():
            write_text(COSMIC_DIR / f"com.system76.CosmicTheme.{mode_dir}/v2/{k}", v + "\n")
        for k, v in b_dict.items():
            write_text(COSMIC_DIR / f"com.system76.CosmicTheme.{mode_dir}.Builder/v2/{k}", v + "\n")

        # Native COSMIC Theme Bundle (appears inside COSMIC Settings -> Appearance)
        bundle_prefix = f"com.system76.CosmicThemeBundle.{slug}"
        write_text(
            BUNDLES_DIR / f"{bundle_prefix}.Package/v1/package_id",
            f'"{bundle_prefix}"\n',
        )
        write_text(
            BUNDLES_DIR / f"{bundle_prefix}.Package/v1/version",
            f'"{cfg["meta"]["version"]}"\n',
        )
        write_text(
            BUNDLES_DIR / f"{bundle_prefix}.Theme/v2/base",
            ron_struct_from_dict(t_dict, THEME_FIELD_ORDER),
        )
        write_text(
            BUNDLES_DIR / f"{bundle_prefix}.Builder/v2/base",
            ron_struct_from_dict(b_dict, BUILDER_FIELD_ORDER),
        )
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
        write_text(BUNDLES_DIR / f"{bundle_prefix}.Background/v1/all", bg_ron)

    # 3. CosmicComp (Floating by default, no thick active hint)
    wm = cfg["window_management"]
    write_text(COSMIC_DIR / "com.system76.CosmicComp/v1/autotile", f"{str(wm['autotile']).lower()}\n")
    write_text(COSMIC_DIR / "com.system76.CosmicComp/v1/active_hint", f"{str(wm['active_hint']).lower()}\n")
    write_text(COSMIC_DIR / "com.system76.CosmicComp/v1/edge_snap_threshold", f"{wm['edge_snap_threshold']}\n")

    # 4. CosmicTk (Compact headerbars, Standard spacing, Global GTK/Qt theming)
    write_text(COSMIC_DIR / "com.system76.CosmicTk/v1/header_size", f"{wm['header_size']}\n")
    write_text(COSMIC_DIR / "com.system76.CosmicTk/v1/interface_density", f"{wm['interface_density']}\n")
    write_text(COSMIC_DIR / "com.system76.CosmicTk/v1/show_minimize", f"{str(wm['show_minimize']).lower()}\n")
    write_text(COSMIC_DIR / "com.system76.CosmicTk/v1/show_maximize", f"{str(wm['show_maximize']).lower()}\n")
    write_text(
        COSMIC_DIR / "com.system76.CosmicTk/v1/apply_theme_global",
        f"{str(wm['apply_theme_global']).lower()}\n",
    )

    # 5. Panel & Dock configs + Custom Layout preset
    write_panel_configs(COSMIC_DIR, cfg, layout_mode=False)

    layout_slug = cfg["meta"]["layout_id"]
    layout_root = LAYOUT_DIR / layout_slug
    write_text(
        layout_root / "layout.kdl",
        f'id 10\nname en="{cfg["meta"]["layout_name"]}"\n',
    )
    write_panel_configs(layout_root, cfg, layout_mode=True)
    # Reuse stock layout icon if available so COSMIC Settings renders a thumbnail
    stock_icon = Path("/usr/share/cosmic-layouts/top-panel-and-bottom-dock/icon.png")
    if stock_icon.is_file():
        shutil.copy2(stock_icon, layout_root / "icon.png")

    # 6. Interactive visual preview
    generate_preview_html(cfg)
    print(f"Generated COSMIC configs in {COSMIC_DIR}")
    print(f"Generated Theme Bundles in {BUNDLES_DIR}")
    print(f"Generated Layout preset in {layout_root}")
    print(f"Generated interactive preview at {PREVIEW_PATH}")


if __name__ == "__main__":
    main()
