# Subtract

A minimal, macOS-polished, translucent glass UX layer for **Pop!_OS 26.04 (COSMIC 1.11.0)** packaged as a conflict-free `.deb`.

## Aesthetic & UX Principles
- **Minimal & distraction-free:** Zero thick active-window borders (`active_hint: 0`), quiet neutral surfaces, curated minimal dock favorites, and zero duplicate panel/dock buttons.
- **Translucent frosted glass:** COSMIC Theme v2 `High2` frosted blur across windows, panels, applets, and system UI, paired with translucent menu bar (`0.74`) and floating glass dock (`0.72`).
- **Ultra-clean typography:** `Inter` + `JetBrains Mono`.
- **Pointer-first (NOT keyboard-first):** Floating windows by default (`autotile: false`), click-to-focus, always-visible minimize & maximize buttons on compact titlebars, natural two-finger trackpad scrolling + clickfinger + tap-to-click, and single-click visual access to Apps & Workspaces.

## Quick Commands
- `make build` — Regenerate all COSMIC configs, Subtract Theme Bundles, Layout preset, and `preview.html` from `palette.json`.
- `make apply` — Back up `~/.config/cosmic` and apply live to your current desktop.
- `make revert` — Restore your original COSMIC config backup.
- `make deb` — Build `dist/subtract_<version>_all.deb`.
- `sudo apt install ./dist/subtract_0.1.0_all.deb` — Install system-wide (pulls in Inter, JetBrains Mono, elementary icons, and Papirus icons via `Recommends`).
