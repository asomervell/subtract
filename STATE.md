# Subtract — Project State & Session Handoff

Historical snapshot from the initial desktop setup. For the November 2026 remote
rendering work, read [REMOTE_RENDERING_HANDOFF.md](REMOTE_RENDERING_HANDOFF.md).
The versions, installed-system state, and next steps below predate that work.

- **Working Name / Package:** `subtract` (`v0.1.0`)
- **Repository:** `/home/andrew/subtract` (Git-tracked)
- **Conversation ID (Antigravity CLI):** `e5e96b62-7f9e-419d-a90c-e462008749aa`
- **Target OS:** Pop!_OS 26.04 LTS (`resolute`) · COSMIC `1.11.0` (Wayland)

## Core Design Principles
- **Aesthetic:** Minimal macOS-like polish, ultra-clean typography, translucent frosted glass, distraction-free.
- **Interaction Model:** **Pointer-first (NOT keyboard-first)** — floating windows by default (`autotile: false`, click-to-focus, always-visible minimize & maximize buttons on compact titlebars, natural two-finger scrolling, Clickfinger right-click, tap-to-click).
- **Color Direction (`https://brand.tryhamster.com/`):**
  - Strictly **zero blue cast** and **zero brown cast**.
  - **Paper & Architectural Stone + Monochrome Ink** carry the entire UI.
  - **Subtract Paper (Light — default):** `#F7F6F2` shell, `#FCFCFA` primary, `#F0EFE9` secondary, `#FFFFFF` cards, `#E5E4DE` hairline, `#181817` monochrome ink, `#73716C` graphite muted text.
  - **Subtract Stone (Dark):** `#141413` shell, `#1A1A19` primary, `#232321` secondary, `#292826` controls, `#2C2B29` hairline, `#F6F5F0` paper ink, `#9C9A95` stone muted text.
  - Status tokens reserved strictly for high-signal status (`#00C950`, `#FF6900`, `#FB2C36`).
- **Geometry & Glass:** `active_hint: 0`, COSMIC Theme v2 `frosted: High2` across windows/panels/applets/system UI, `--radius: 0.65rem` (`radius_m: 10.5`), stock COSMIC spacing preserved (`interface_density: Standard`), compact titlebars (`header_size: Compact`).
- **Layout (`subtract-glass`):**
  - Slim `XS` top menu bar (`opacity: 0.74`): Workspaces (left) · Clock (center) · StatusArea/Audio/Bluetooth/Network/Battery/Notifications/Power (right).
  - Compact `S` floating glass dock (`opacity: 0.72`, radius `14`, margin `6`): Applications · Curated App List · Minimize. Zero duplicated buttons.
- **Typography:** `Inter` + `JetBrains Mono`.

## Installed System State (Verified)
- `subtract 0.1.0` installed via `apt` (`0` conflicts across `454` files, `100%` COSMIC Theme v2 parity).
- Installed packages: `fonts-inter`, `fonts-inter-variable`, `fonts-jetbrains-mono`, `elementary-icon-theme`, `papirus-icon-theme`.
- Bespoke wallpapers installed to `/usr/share/backgrounds/subtract/`: `subtract-paper.png` and `subtract-stone.png`.
- Applied live to `~/.config/cosmic` via `subtract-apply` (original backup saved at `~/.config/subtract-backups/initial`, reversible via `subtract-revert`).

## Open Next Steps (After Restart)
1. Review the fully refreshed desktop post-restart (fonts, titlebars, translucent glass, top bar & dock).
2. Choose default icon theme (compare `elementary`, `Papirus`, `Papirus-Dark`, `Adwaita` in `preview.html`, or evaluate a custom macOS-style icon pack such as WhiteSur / Colloid).
3. Dial in fine visual polish: panel/dock opacity & applet placement (e.g., centered vs. right-aligned clock), glass contrast, notification/launcher styling, and curated default apps.
4. Bump `palette.json` version and rebuild `dist/subtract_<version>_all.deb` via `make deb`.
