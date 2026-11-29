# clean-cosmic

A clean, frosted, floating-by-default UX layer for **Pop!_OS 26.04 (COSMIC 1.11.0)** packaged as a conflict-free `.deb`.

## Design Principles
- **No thick borders or loud accents:** `active_hint: 0`, neutral restrained surfaces, customizable hex palette in `palette.json`.
- **Frosted glass everywhere:** COSMIC Theme v2 frosted blur (`High`) across windows, panels, applets, and system UI.
- **No redundancy or bulk:** Compact window headerbars (`header_size: Compact`), slim `XS` top bar (workspaces + clock + essential status only), compact `S` floating dock (no duplicate workspace/launcher buttons).
- **Floating by default:** `autotile: false` with subtle edge snapping.
- **Crisp typography:** `Inter` + `JetBrains Mono`.
- **Zero OS fork needed:** Installs via `.deb` without colliding with upstream Pop!_OS packages.

## Quick Commands
- `make build` — Regenerate all COSMIC configs, theme bundles, layout preset, and `preview.html` from `palette.json`.
- `make apply` — Back up `~/.config/cosmic` and apply live to your current desktop.
- `make revert` — Restore your original COSMIC config backup.
- `make deb` — Build `dist/clean-cosmic_<version>_all.deb`.
- `sudo apt install ./dist/clean-cosmic_0.1.0_all.deb` — Install system-wide (pulls in `fonts-inter`, `fonts-jetbrains-mono`, and `papirus-icon-theme` via `Recommends`).
