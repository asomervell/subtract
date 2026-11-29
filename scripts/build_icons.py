#!/usr/bin/env python3
"""
Subtract Icon Theme Generator — zero-dependency SVG Liquid Glass squircle icons.

Generates three cohesive macOS Tahoe-inspired translucent squircle icon themes:
  - Subtract-Glass-Light : Translucent cotton-white frosted glass + monochrome ink (#181817)
  - Subtract-Glass-Dark  : Translucent smoked stone glass + monochrome paper ink (#F6F5F0)
  - Subtract-Glass-Color : Translucent glass squircles with restrained macOS-familiar accents

All icons are pure scalable SVG (64x64 viewBox) designed to render razor-sharp at 2x Retina
in COSMIC's dock, app library, launcher, and files without external rendering dependencies.
"""

from __future__ import annotations

import os
import shutil
from pathlib import Path

# True continuous superellipse squircle path (centered in 64x64, 54x54 tile: x=5..59, y=5..59)
SQUIRCLE_OUTER = (
    "M 32 5 "
    "C 47.6 5 59 5.9 59 32 "
    "C 59 58.1 47.6 59 32 59 "
    "C 16.4 59 5 58.1 5 32 "
    "C 5 5.9 16.4 5 32 5 Z"
)

# 1px inset squircle for the top specular Liquid Glass rim highlight
SQUIRCLE_INNER = (
    "M 32 6 "
    "C 47.0 6 58 6.9 58 32 "
    "C 58 57.1 47.0 58 32 58 "
    "C 17.0 58 6 57.1 6 32 "
    "C 6 6.9 17.0 6 32 6 Z"
)

# Soft grounding shadow shifted +1.4px down
SQUIRCLE_SHADOW = (
    "M 32 6.6 "
    "C 47.6 6.6 59 7.5 59 33.4 "
    "C 59 59.5 47.6 60.4 32 60.4 "
    "C 16.4 60.4 5 59.5 5 33.4 "
    "C 5 7.5 16.4 6.6 32 6.6 Z"
)


# ---------------------------------------------------------------------------
# Color presets for the optional Subtract-Glass-Color variant
# Each entry: (top_hex, bottom_hex, glyph_hex, glyph_soft_hex)
# ---------------------------------------------------------------------------

COLOR_ACCENTS: dict[str, tuple[str, str, str, str]] = {
    "files": ("#5B9BF8", "#3472DB", "#FFFFFF", "#FFFFFF4D"),
    "terminal": ("#2C2C2A", "#151514", "#F6F5F0", "#F6F5F040"),
    "chrome": ("#FFFFFF", "#E9E8E3", "#2B6EEB", "#2B6EEB2E"),
    "firefox": ("#F57C3A", "#D94452", "#FFFFFF", "#FFFFFF47"),
    "chatgpt": ("#1E8E6E", "#12634C", "#FFFFFF", "#FFFFFF45"),
    "onepassword": ("#2E7CF6", "#1A56C4", "#FFFFFF", "#FFFFFF47"),
    "subtract": ("#262624", "#141413", "#F6F5F0", "#F6F5F042"),
    "settings": ("#9A9994", "#6B6A66", "#FFFFFF", "#FFFFFF45"),
    "editor": ("#F9F8F4", "#E6E4DC", "#181817", "#1818172E"),
    "store": ("#3B82F6", "#2563EB", "#FFFFFF", "#FFFFFF47"),
    "apps": ("#686762", "#403F3C", "#FFFFFF", "#FFFFFF45"),
    "workspaces": ("#5E72E4", "#3F51B5", "#FFFFFF", "#FFFFFF45"),
    "minimize": ("#8E8D88", "#62615D", "#FFFFFF", "#FFFFFF45"),
    "obsidian": ("#8B5CF6", "#5B21B6", "#FFFFFF", "#FFFFFF45"),
    "code": ("#2D8CEB", "#1565C0", "#FFFFFF", "#FFFFFF45"),
    "slack": ("#611F69", "#421249", "#FFFFFF", "#FFFFFF45"),
    "chat": ("#5865F2", "#3B44B8", "#FFFFFF", "#FFFFFF45"),
    "media": ("#EC4899", "#BE185D", "#FFFFFF", "#FFFFFF45"),
    "music": ("#22C55E", "#15803D", "#FFFFFF", "#FFFFFF45"),
    "screenshot": ("#64748B", "#334155", "#FFFFFF", "#FFFFFF45"),
    "viewer": ("#0EA5E9", "#0369A1", "#FFFFFF", "#FFFFFF45"),
    "monitor": ("#10B981", "#047857", "#FFFFFF", "#FFFFFF45"),
    "document": ("#3B82F6", "#1D4ED8", "#FFFFFF", "#FFFFFF45"),
    "spreadsheet": ("#22C55E", "#15803D", "#FFFFFF", "#FFFFFF45"),
    "slides": ("#F97316", "#C2410C", "#FFFFFF", "#FFFFFF45"),
    "trash": ("#E8E7E1", "#CFCdc5", "#3A3936", "#3A393630"),
}


def render_glass_tile(variant: str, glyph_svg: str, accent_key: str = "settings") -> str:
    """Wrap a centered 64x64 minimalist glyph inside a translucent Liquid Glass squircle."""
    if variant == "light":
        # Translucent frosted cotton-paper glass (light mode)
        bg_top, bg_top_op = "#FFFFFF", "0.78"
        bg_bot, bg_bot_op = "#EEEDE7", "0.58"
        sheen_op = "0.62"
        rim_top, rim_top_op = "#FFFFFF", "0.92"
        rim_bot, rim_bot_op = "#181817", "0.10"
        outer_stroke, outer_op = "#181817", "0.14"
        shadow_op = "0.10"
        fg = "#181817"
        fg_soft = "#181817"
        fg_soft_op = "0.16"
        fg_mid_op = "0.52"
    elif variant == "dark":
        # Translucent smoked architectural-stone glass (dark mode)
        bg_top, bg_top_op = "#3A3936", "0.72"
        bg_bot, bg_bot_op = "#1A1A18", "0.62"
        sheen_op = "0.16"
        rim_top, rim_top_op = "#FFFFFF", "0.30"
        rim_bot, rim_bot_op = "#FFFFFF", "0.06"
        outer_stroke, outer_op = "#000000", "0.48"
        shadow_op = "0.28"
        fg = "#F6F5F0"
        fg_soft = "#F6F5F0"
        fg_soft_op = "0.16"
        fg_mid_op = "0.55"
    else:
        # Optional restrained translucent color squircle (MacTahoe-familiar)
        top_c, bot_c, fg, _ = COLOR_ACCENTS.get(accent_key, COLOR_ACCENTS["settings"])
        bg_top, bg_top_op = top_c, "0.90"
        bg_bot, bg_bot_op = bot_c, "0.84"
        sheen_op = "0.26"
        rim_top, rim_top_op = "#FFFFFF", "0.52"
        rim_bot, rim_bot_op = "#000000", "0.12"
        outer_stroke, outer_op = "#000000", "0.18"
        shadow_op = "0.18"
        fg_soft = fg
        fg_soft_op = "0.22"
        fg_mid_op = "0.68"

    rendered_glyph = (
        glyph_svg.replace("{FG}", fg)
        .replace("{FG_SOFT}", fg_soft)
        .replace("{FG_SOFT_OP}", fg_soft_op)
        .replace("{FG_MID_OP}", fg_mid_op)
    )

    return f"""<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="3.5 3.5 57 57" width="64" height="64">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="{bg_top}" stop-opacity="{bg_top_op}"/>
      <stop offset="100%" stop-color="{bg_bot}" stop-opacity="{bg_bot_op}"/>
    </linearGradient>
    <linearGradient id="sheen" x1="0.15" y1="0" x2="0.65" y2="0.72">
      <stop offset="0%" stop-color="#FFFFFF" stop-opacity="{sheen_op}"/>
      <stop offset="55%" stop-color="#FFFFFF" stop-opacity="0"/>
    </linearGradient>
    <linearGradient id="rim" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="{rim_top}" stop-opacity="{rim_top_op}"/>
      <stop offset="100%" stop-color="{rim_bot}" stop-opacity="{rim_bot_op}"/>
    </linearGradient>
  </defs>
  <path d="{SQUIRCLE_SHADOW}" fill="#000000" fill-opacity="{shadow_op}"/>
  <path d="{SQUIRCLE_OUTER}" fill="url(#bg)"/>
  <path d="{SQUIRCLE_OUTER}" fill="url(#sheen)"/>
  <path d="{SQUIRCLE_INNER}" fill="none" stroke="url(#rim)" stroke-width="1.15"/>
  <path d="{SQUIRCLE_OUTER}" fill="none" stroke="{outer_stroke}" stroke-opacity="{outer_op}" stroke-width="0.9"/>
  <g stroke-linecap="round" stroke-linejoin="round">
{rendered_glyph}
  </g>
</svg>
"""


# ---------------------------------------------------------------------------
# Bespoke minimalist vector glyphs (centered inside 64x64 squircle)
# ---------------------------------------------------------------------------

GLYPHS: dict[str, tuple[str, str]] = {
    # 1. Files — calm macOS-familiar architectural folder
    "files": (
        "files",
        """    <path d="M18 22.5 C18 20.6 19.6 19 21.5 19 H27.4 C28.6 19 29.7 19.6 30.3 20.6 L31.7 22.8 H42.5 C44.4 22.8 46 24.4 46 26.3 V41.5 C46 43.4 44.4 45 42.5 45 H21.5 C19.6 45 18 43.4 18 41.5 Z" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.2"/>
    <path d="M18 27.5 H46" stroke="{FG}" stroke-width="1.8" stroke-opacity="{FG_MID_OP}"/>""",
    ),
    # 2. Terminal — precision prompt >_
    "terminal": (
        "terminal",
        """    <rect x="17" y="19" width="30" height="26" rx="5.5" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>
    <path d="M23.5 27.5 L29 32 L23.5 36.5" fill="none" stroke="{FG}" stroke-width="2.4"/>
    <path d="M32.5 36.5 H40" fill="none" stroke="{FG}" stroke-width="2.4"/>""",
    ),
    # 3. Chrome — iconic minimalist 3-spoke geometric aperture
    "chrome": (
        "chrome",
        """    <circle cx="32" cy="32" r="14.5" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.2"/>
    <circle cx="32" cy="32" r="5.6" fill="{FG}" fill-opacity="0.14" stroke="{FG}" stroke-width="2.2"/>
    <line x1="32" y1="26.4" x2="45.2" y2="26.4" stroke="{FG}" stroke-width="2.1"/>
    <line x1="27.2" y1="34.8" x2="20.6" y2="23.4" stroke="{FG}" stroke-width="2.1"/>
    <line x1="36.8" y1="34.8" x2="30.2" y2="46.2" stroke="{FG}" stroke-width="2.1"/>""",
    ),
    # 4. Firefox — clean orbital globe & sweep
    "firefox": (
        "firefox",
        """    <circle cx="32" cy="32" r="14.2" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.2"/>
    <ellipse cx="32" cy="32" rx="6.6" ry="14.2" fill="none" stroke="{FG}" stroke-width="1.8" stroke-opacity="{FG_MID_OP}"/>
    <line x1="18.2" y1="32" x2="45.8" y2="32" stroke="{FG}" stroke-width="1.8" stroke-opacity="{FG_MID_OP}"/>
    <path d="M22.5 21.8 C27.5 18.8 36.5 19.2 41.5 24.4" fill="none" stroke="{FG}" stroke-width="2.4"/>""",
    ),
    # 5. ChatGPT / AI — clean 6-lobe geometric rosette
    "chatgpt": (
        "chatgpt",
        """    <circle cx="32" cy="32" r="14" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="none"/>
    <g fill="none" stroke="{FG}" stroke-width="2.1">
      <path d="M32 18.5 C36.5 18.5 39.5 21.8 38.2 26.2 L32 32 L25.8 26.2 C24.5 21.8 27.5 18.5 32 18.5 Z"/>
      <path d="M43.7 25.2 C45.9 29.1 44.5 33.4 40.1 34.4 L32 32 L34.0 23.8 C37.2 20.5 41.5 21.4 43.7 25.2 Z"/>
      <path d="M43.7 38.8 C41.5 42.6 37.2 43.5 34.0 40.2 L32 32 L40.1 29.6 C44.5 30.6 45.9 34.9 43.7 38.8 Z"/>
      <path d="M32 45.5 C27.5 45.5 24.5 42.2 25.8 37.8 L32 32 L38.2 37.8 C39.5 42.2 36.5 45.5 32 45.5 Z"/>
      <path d="M20.3 38.8 C18.1 34.9 19.5 30.6 23.9 29.6 L32 32 L30.0 40.2 C26.8 43.5 22.5 42.6 20.3 38.8 Z"/>
      <path d="M20.3 25.2 C22.5 21.4 26.8 20.5 30.0 23.8 L32 32 L23.9 34.4 C19.5 33.4 18.1 29.1 20.3 25.2 Z"/>
    </g>
    <circle cx="32" cy="32" r="3.4" fill="{FG}"/>""",
    ),
    # 6. 1Password — precision concentric vault dial + keyhole cylinder
    "onepassword": (
        "onepassword",
        """    <circle cx="32" cy="32" r="14.5" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.2"/>
    <circle cx="32" cy="32" r="9.6" fill="none" stroke="{FG}" stroke-width="1.7" stroke-opacity="{FG_MID_OP}" stroke-dasharray="3.2 2.8"/>
    <rect x="29.6" y="24.2" width="4.8" height="15.6" rx="2.4" fill="{FG}"/>""",
    ),
    # 7. Subtract Settings — iconic minus bar + dual precision sliders
    "subtract": (
        "subtract",
        """    <line x1="20" y1="24" x2="44" y2="24" stroke="{FG}" stroke-width="2.3"/>
    <circle cx="28" cy="24" r="3.2" fill="{FG}"/>
    <line x1="20" y1="32" x2="44" y2="32" stroke="{FG}" stroke-width="2.6"/>
    <line x1="20" y1="40" x2="44" y2="40" stroke="{FG}" stroke-width="2.3"/>
    <circle cx="36" cy="40" r="3.2" fill="{FG}"/>""",
    ),
    # 8. COSMIC Settings — clean precision gear ring
    "settings": (
        "settings",
        """    <circle cx="32" cy="32" r="11.2" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.2"/>
    <circle cx="32" cy="32" r="4.6" fill="none" stroke="{FG}" stroke-width="2.2"/>
    <g stroke="{FG}" stroke-width="2.6">
      <line x1="32" y1="16.8" x2="32" y2="20.4"/>
      <line x1="32" y1="43.6" x2="32" y2="47.2"/>
      <line x1="16.8" y1="32" x2="20.4" y2="32"/>
      <line x1="43.6" y1="32" x2="47.2" y2="32"/>
      <line x1="21.3" y1="21.3" x2="23.8" y2="23.8"/>
      <line x1="40.2" y1="40.2" x2="42.7" y2="42.7"/>
      <line x1="42.7" y1="21.3" x2="40.2" y2="23.8"/>
      <line x1="23.8" y1="40.2" x2="21.3" y2="42.7"/>
    </g>""",
    ),
    # 9. Text Editor — calm page + fine typography rules
    "editor": (
        "editor",
        """    <rect x="20" y="17.5" width="24" height="29" rx="4.2" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>
    <line x1="25" y1="25" x2="39" y2="25" stroke="{FG}" stroke-width="2.1"/>
    <line x1="25" y1="31.5" x2="39" y2="31.5" stroke="{FG}" stroke-width="2.1" stroke-opacity="{FG_MID_OP}"/>
    <line x1="25" y1="38" x2="34" y2="38" stroke="{FG}" stroke-width="2.1" stroke-opacity="{FG_MID_OP}"/>""",
    ),
    # 10. COSMIC Store — clean minimalist bag
    "store": (
        "store",
        """    <path d="M21 25.5 H43 L41.5 44.5 C41.4 45.8 40.3 46.8 39 46.8 H25 C23.7 46.8 22.6 45.8 22.5 44.5 Z" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.2"/>
    <path d="M26.5 25.5 V22.5 C26.5 19.5 29 17.2 32 17.2 C35 17.2 37.5 19.5 37.5 22.5 V25.5" fill="none" stroke="{FG}" stroke-width="2.2"/>
    <circle cx="27.5" cy="31" r="1.4" fill="{FG}"/>
    <circle cx="36.5" cy="31" r="1.4" fill="{FG}"/>""",
    ),
    # 11. App Library / Launchpad — crisp 3x3 rounded squircle matrix
    "apps": (
        "apps",
        """    <g fill="{FG}">
      <rect x="19" y="19" width="6.2" height="6.2" rx="1.8"/>
      <rect x="28.9" y="19" width="6.2" height="6.2" rx="1.8"/>
      <rect x="38.8" y="19" width="6.2" height="6.2" rx="1.8"/>
      <rect x="19" y="28.9" width="6.2" height="6.2" rx="1.8"/>
      <rect x="28.9" y="28.9" width="6.2" height="6.2" rx="1.8"/>
      <rect x="38.8" y="28.9" width="6.2" height="6.2" rx="1.8"/>
      <rect x="19" y="38.8" width="6.2" height="6.2" rx="1.8"/>
      <rect x="28.9" y="38.8" width="6.2" height="6.2" rx="1.8"/>
      <rect x="38.8" y="38.8" width="6.2" height="6.2" rx="1.8"/>
    </g>""",
    ),
    # 12. Workspaces — layered floating panes
    "workspaces": (
        "workspaces",
        """    <rect x="18" y="21" width="18" height="15" rx="3.4" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>
    <rect x="28" y="28" width="18" height="15" rx="3.4" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>""",
    ),
    # 13. Minimize / Dock Tray
    "minimize": (
        "minimize",
        """    <rect x="19" y="19" width="26" height="18" rx="4" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>
    <line x1="25" y1="30" x2="39" y2="30" stroke="{FG}" stroke-width="2.2"/>
    <line x1="21" y1="43" x2="43" y2="43" stroke="{FG}" stroke-width="2.4"/>""",
    ),
    # 14. Obsidian — faceted minimal crystal
    "obsidian": (
        "obsidian",
        """    <polygon points="33.5,17 44.5,27 40.5,45.5 26.5,46.5 19.5,33 25,21.5" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.2"/>
    <polyline points="33.5,17 31,32 40.5,45.5" fill="none" stroke="{FG}" stroke-width="1.8" stroke-opacity="{FG_MID_OP}"/>
    <line x1="31" y1="32" x2="19.5" y2="33" stroke="{FG}" stroke-width="1.8" stroke-opacity="{FG_MID_OP}"/>""",
    ),
    # 15. Code / IDE (VS Code, Zed, Cursor) — crisp </>
    "code": (
        "code",
        """    <polyline points="25,24.5 18,32 25,39.5" fill="none" stroke="{FG}" stroke-width="2.4"/>
    <polyline points="39,24.5 46,32 39,39.5" fill="none" stroke="{FG}" stroke-width="2.4"/>
    <line x1="34.6" y1="22" x2="29.4" y2="42" stroke="{FG}" stroke-width="2.2" stroke-opacity="{FG_MID_OP}"/>""",
    ),
    # 16. Slack — crisp minimalist hash grid
    "slack": (
        "slack",
        """    <line x1="26.5" y1="19" x2="26.5" y2="45" stroke="{FG}" stroke-width="2.6"/>
    <line x1="37.5" y1="19" x2="37.5" y2="45" stroke="{FG}" stroke-width="2.6"/>
    <line x1="19" y1="26.5" x2="45" y2="26.5" stroke="{FG}" stroke-width="2.6"/>
    <line x1="19" y1="37.5" x2="45" y2="37.5" stroke="{FG}" stroke-width="2.6"/>""",
    ),
    # 17. Chat / Messaging (Discord, Signal, Telegram)
    "chat": (
        "chat",
        """    <path d="M19 25.5 C19 21.4 22.4 18.5 26.8 18.5 H37.2 C41.6 18.5 45 21.4 45 25.5 V34.5 C45 38.6 41.6 41.5 37.2 41.5 H29.5 L22.5 46 V41.2 C20.3 40.0 19 37.6 19 34.5 Z" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.2"/>
    <circle cx="27.2" cy="30" r="1.7" fill="{FG}"/>
    <circle cx="32" cy="30" r="1.7" fill="{FG}"/>
    <circle cx="36.8" cy="30" r="1.7" fill="{FG}"/>""",
    ),
    # 18. Media Player — clean play triangle inside subtle ring
    "media": (
        "media",
        """    <circle cx="32" cy="32" r="14.2" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>
    <polygon points="28.5,24.8 40.2,32 28.5,39.2" fill="{FG}"/>""",
    ),
    # 19. Music / Spotify — clean acoustic wave arcs
    "music": (
        "music",
        """    <circle cx="32" cy="32" r="14.2" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>
    <path d="M23.5 27.2 C29.2 25.2 35.8 25.8 40.8 28.6" fill="none" stroke="{FG}" stroke-width="2.4"/>
    <path d="M25.0 32.5 C29.8 31.0 35.2 31.5 39.2 33.8" fill="none" stroke="{FG}" stroke-width="2.2"/>
    <path d="M26.6 37.6 C30.4 36.6 34.4 37.0 37.4 38.6" fill="none" stroke="{FG}" stroke-width="2.0"/>""",
    ),
    # 20. Screenshot — clean viewfinder brackets + center lens
    "screenshot": (
        "screenshot",
        """    <path d="M19 26 V22 C19 20.3 20.3 19 22 19 H26" fill="none" stroke="{FG}" stroke-width="2.3"/>
    <path d="M38 19 H42 C43.7 19 45 20.3 45 22 V26" fill="none" stroke="{FG}" stroke-width="2.3"/>
    <path d="M45 38 V42 C45 43.7 43.7 45 42 45 H38" fill="none" stroke="{FG}" stroke-width="2.3"/>
    <path d="M26 45 H22 C20.3 45 19 43.7 19 42 V38" fill="none" stroke="{FG}" stroke-width="2.3"/>
    <circle cx="32" cy="32" r="5.5" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.2"/>""",
    ),
    # 21. Image Viewer — framed horizon
    "viewer": (
        "viewer",
        """    <rect x="18" y="20" width="28" height="24" rx="4.5" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>
    <circle cx="25.5" cy="27" r="2.2" fill="{FG}"/>
    <path d="M19.5 40.5 L28 32.5 L34 38 L38.5 34 L44.5 40.5" fill="none" stroke="{FG}" stroke-width="2.1"/>""",
    ),
    # 22. System Monitor — crisp pulse waveform
    "monitor": (
        "monitor",
        """    <rect x="18" y="20" width="28" height="24" rx="4.5" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>
    <polyline points="21,33 26.5,33 29.5,25.5 33.5,38.5 36.8,31 43,31" fill="none" stroke="{FG}" stroke-width="2.3"/>""",
    ),
    # 23. Document / Writer / PDF
    "document": (
        "document",
        """    <path d="M21 17.5 H35.5 L43 25 V46.5 H21 Z" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>
    <polyline points="35.5,17.5 35.5,25 43,25" fill="none" stroke="{FG}" stroke-width="2.0"/>
    <line x1="25.5" y1="31.5" x2="38.5" y2="31.5" stroke="{FG}" stroke-width="2.0"/>
    <line x1="25.5" y1="37.5" x2="36" y2="37.5" stroke="{FG}" stroke-width="2.0" stroke-opacity="{FG_MID_OP}"/>""",
    ),
    # 24. Spreadsheet / Calc
    "spreadsheet": (
        "spreadsheet",
        """    <rect x="19" y="19" width="26" height="26" rx="4" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>
    <line x1="19" y1="27.5" x2="45" y2="27.5" stroke="{FG}" stroke-width="1.9"/>
    <line x1="19" y1="36" x2="45" y2="36" stroke="{FG}" stroke-width="1.9" stroke-opacity="{FG_MID_OP}"/>
    <line x1="29" y1="27.5" x2="29" y2="45" stroke="{FG}" stroke-width="1.9" stroke-opacity="{FG_MID_OP}"/>""",
    ),
    # 25. Slides / Impress
    "slides": (
        "slides",
        """    <rect x="18" y="21" width="28" height="20" rx="4" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>
    <line x1="27" y1="45" x2="37" y2="45" stroke="{FG}" stroke-width="2.2"/>
    <line x1="32" y1="41" x2="32" y2="45" stroke="{FG}" stroke-width="2.2"/>
    <circle cx="27" cy="31" r="3.4" fill="none" stroke="{FG}" stroke-width="2.0"/>
    <line x1="34" y1="29" x2="41" y2="29" stroke="{FG}" stroke-width="2.0"/>
    <line x1="34" y1="33.5" x2="39.5" y2="33.5" stroke="{FG}" stroke-width="2.0" stroke-opacity="{FG_MID_OP}"/>""",
    ),
    # 26. Trash — minimalist ribbed vessel
    "trash": (
        "trash",
        """    <line x1="20" y1="23" x2="44" y2="23" stroke="{FG}" stroke-width="2.2"/>
    <path d="M27.5 23 V20 C27.5 18.9 28.4 18 29.5 18 H34.5 C35.6 18 36.5 18.9 36.5 20 V23" fill="none" stroke="{FG}" stroke-width="2.0"/>
    <path d="M22.5 23 L24.5 43.5 C24.6 44.8 25.7 45.8 27 45.8 H37 C38.3 45.8 39.4 44.8 39.5 43.5 L41.5 23" fill="{FG_SOFT}" fill-opacity="{FG_SOFT_OP}" stroke="{FG}" stroke-width="2.1"/>
    <line x1="28.5" y1="29" x2="29.2" y2="40" stroke="{FG}" stroke-width="1.9" stroke-opacity="{FG_MID_OP}"/>
    <line x1="35.5" y1="29" x2="34.8" y2="40" stroke="{FG}" stroke-width="1.9" stroke-opacity="{FG_MID_OP}"/>""",
    ),
}

# Mapping from canonical icon file name -> (glyph_key, subdir, [symlink_aliases])
ICON_MAP: dict[str, tuple[str, str, list[str]]] = {
    "com.system76.CosmicFiles": (
        "files",
        "scalable/apps",
        [
            "system-file-manager",
            "org.gnome.Nautilus",
            "thunar",
            "nemo",
            "dolphin",
            "inode-directory",
        ],
    ),
    "folder": ("files", "scalable/places", ["folder-home", "user-home"]),
    "com.system76.CosmicTerm": (
        "terminal",
        "scalable/apps",
        [
            "utilities-terminal",
            "org.gnome.Terminal",
            "alacritty",
            "kitty",
            "wezterm",
            "com.mitchellh.ghostty",
        ],
    ),
    "google-chrome": (
        "chrome",
        "scalable/apps",
        [
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "brave-browser",
            "vivaldi",
            "web-browser",
        ],
    ),
    "firefox": (
        "firefox",
        "scalable/apps",
        ["firefox-esr", "org.mozilla.firefox", "librewolf", "zen-browser"],
    ),
    "chatgpt": ("chatgpt", "scalable/apps", ["openai", "claude"]),
    "com.onepassword.OnePassword": (
        "onepassword",
        "scalable/apps",
        ["1password", "org.gnome.seahorse.Application", "bitwarden", "keepassxc"],
    ),
    "com.subtract.Settings": ("subtract", "scalable/apps", ["subtract-settings"]),
    "com.system76.CosmicSettings": (
        "settings",
        "scalable/apps",
        [
            "preferences-system",
            "preferences-desktop",
            "preferences-appearance",
            "org.gnome.Settings",
            "gnome-control-center",
        ],
    ),
    "com.system76.CosmicEdit": (
        "editor",
        "scalable/apps",
        ["text-editor", "accessories-text-editor", "gvim", "vim", "nvim"],
    ),
    "com.system76.CosmicStore": (
        "store",
        "scalable/apps",
        ["system-software-install", "org.gnome.Software", "io.elementary.appcenter"],
    ),
    "com.system76.CosmicAppLibrary": (
        "apps",
        "scalable/apps",
        [
            "com.system76.CosmicPanelAppButton",
            "com.system76.CosmicLauncher",
            "com.system76.CosmicAppList",
        ],
    ),
    "com.system76.CosmicWorkspaces": (
        "workspaces",
        "scalable/apps",
        [
            "com.system76.CosmicPanelWorkspacesButton",
            "com.system76.CosmicAppletWorkspaces",
        ],
    ),
    "com.system76.CosmicAppletMinimize": ("minimize", "scalable/apps", []),
    "md.obsidian.Obsidian": ("obsidian", "scalable/apps", ["obsidian"]),
    "dev.zed.Zed": (
        "code",
        "scalable/apps",
        ["code", "visual-studio-code", "vscodium", "cursor", "antigravity"],
    ),
    "slack": ("slack", "scalable/apps", ["com.slack.Slack"]),
    "discord": (
        "chat",
        "scalable/apps",
        ["com.discordapp.Discord", "telegram", "org.telegram.desktop", "signal-desktop"],
    ),
    "com.system76.CosmicPlayer": ("media", "scalable/apps", ["vlc", "mpv", "totem"]),
    "spotify": ("music", "scalable/apps", ["com.spotify.Client", "rhythmbox"]),
    "com.system76.CosmicScreenshot": ("screenshot", "scalable/apps", ["org.gnome.SimpleScan"]),
    "com.system76.CosmicViewer": ("viewer", "scalable/apps", ["org.gnome.Loupe", "eog", "gimp"]),
    "com.system76.CosmicMonitor": (
        "monitor",
        "scalable/apps",
        ["org.gnome.DiskUtility", "org.gnome.baobab", "com.system76.Popsicle"],
    ),
    "libreoffice-writer": (
        "document",
        "scalable/apps",
        ["libreoffice-startcenter", "org.gnome.Evince", "document-new"],
    ),
    "libreoffice-calc": ("spreadsheet", "scalable/apps", []),
    "libreoffice-impress": ("slides", "scalable/apps", []),
    "user-trash": ("trash", "scalable/places", ["user-trash-full"]),
}


# Refined macOS-proportioned circular window control symbolic glyphs (16x16)
# Note: libcosmic tints *-symbolic.svg to monochrome headerbar foreground color,
# so crisp circular rings with centered inner marks give calm macOS geometry natively.
WINDOW_ACTION_SVGS: dict[str, str] = {
    "window-close-symbolic.svg": """<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16">
  <circle cx="8" cy="8" r="6.2" fill="currentColor" fill-opacity="0.16" stroke="currentColor" stroke-width="1.2"/>
  <path d="M5.7 5.7 L10.3 10.3 M10.3 5.7 L5.7 10.3" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/>
</svg>
""",
    "window-minimize-symbolic.svg": """<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16">
  <circle cx="8" cy="8" r="6.2" fill="currentColor" fill-opacity="0.12" stroke="currentColor" stroke-width="1.2"/>
  <path d="M5.2 8 H10.8" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>
</svg>
""",
    "window-maximize-symbolic.svg": """<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16">
  <circle cx="8" cy="8" r="6.2" fill="currentColor" fill-opacity="0.12" stroke="currentColor" stroke-width="1.2"/>
  <path d="M5.4 8 H10.6 M8 5.4 V10.6" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/>
</svg>
""",
    "window-restore-symbolic.svg": """<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16">
  <circle cx="8" cy="8" r="6.2" fill="currentColor" fill-opacity="0.12" stroke="currentColor" stroke-width="1.2"/>
  <rect x="5.6" y="5.6" width="4.8" height="4.8" rx="1" fill="none" stroke="currentColor" stroke-width="1.25"/>
</svg>
""",
}


THEMES = [
    (
        "Subtract-Glass-Light",
        "light",
        "Subtract translucent frosted light glass monochromatic icons",
        "Papirus-Light,Adwaita,Cosmic,hicolor",
    ),
    (
        "Subtract-Glass-Dark",
        "dark",
        "Subtract translucent smoked dark glass monochromatic icons",
        "Papirus-Dark,Adwaita,Cosmic,hicolor",
    ),
    (
        "Subtract-Glass-Color",
        "color",
        "Subtract translucent glass squircle icons with restrained color accents",
        "Papirus,Adwaita,Cosmic,hicolor",
    ),
]


def generate_icon_theme(out_dir: Path, name: str, variant: str, comment: str, inherits: str) -> None:
    if out_dir.exists():
        shutil.rmtree(out_dir)

    for sub in ("scalable/apps", "scalable/places", "scalable/actions"):
        (out_dir / sub).mkdir(parents=True, exist_ok=True)

    index_theme = f"""[Icon Theme]
Name={name}
Comment={comment}
Inherits={inherits}
Example=com.system76.CosmicFiles
Directories=scalable/apps,scalable/places,scalable/actions

[scalable/apps]
Context=Applications
Size=64
MinSize=16
MaxSize=512
Type=Scalable

[scalable/places]
Context=Places
Size=64
MinSize=16
MaxSize=512
Type=Scalable

[scalable/actions]
Context=Actions
Size=16
MinSize=16
MaxSize=64
Type=Scalable
"""
    (out_dir / "index.theme").write_text(index_theme, encoding="utf-8")

    # Generate app & place icons + symlinks
    for canonical, (glyph_key, subdir, aliases) in ICON_MAP.items():
        accent_key, glyph_svg = GLYPHS[glyph_key]
        svg_text = render_glass_tile(variant, glyph_svg, accent_key=accent_key)
        target_file = out_dir / subdir / f"{canonical}.svg"
        target_file.write_text(svg_text, encoding="utf-8")

        for alias in aliases:
            alias_path = out_dir / subdir / f"{alias}.svg"
            if alias_path.exists() or alias_path.is_symlink():
                alias_path.unlink()
            os.symlink(f"{canonical}.svg", alias_path)

    # Generate refined circular symbolic window control glyphs
    for fn, svg_text in WINDOW_ACTION_SVGS.items():
        (out_dir / "scalable/actions" / fn).write_text(svg_text, encoding="utf-8")


def generate_all_icon_themes(icons_root: Path) -> list[Path]:
    icons_root.mkdir(parents=True, exist_ok=True)
    created: list[Path] = []
    for name, variant, comment, inherits in THEMES:
        out_dir = icons_root / name
        generate_icon_theme(out_dir, name, variant, comment, inherits)
        created.append(out_dir)
    return created


if __name__ == "__main__":
    root = Path(__file__).resolve().parent.parent
    out = root / "generated" / "icons"
    themes = generate_all_icon_themes(out)
    print(f"Generated {len(themes)} Subtract Glass icon themes in {out}: {[t.name for t in themes]}")
