# Upstream COSMIC / `libcosmic` Patches

Subtract intentionally ships **zero binary forks** of `cosmic-panel`, `cosmic-comp`, or stock COSMIC applications so that `apt upgrade` stays 100% conflict-free and `subtract-revert` remains a clean one-command rollback.

Instead, Subtract achieves its Look & Feel via:
1. **Native COSMIC theme & panel keys** (`background.divider` specular glass rim, `corner_radii` Tahoe pills, `frosted` glass blur, `window_controls_style` in Subtract Settings, and GTK `button-layout` sync).
2. **Upstreamable proposals** documented here so every native COSMIC application (Files, Terminal, Settings, Store, Text Editor) can inherit the same capabilities directly from `pop-os/libcosmic`.

---

## 1. Left-Side macOS Traffic Lights in `libcosmic` (`libcosmic-traffic-lights.patch`)

### Why
Today, `libcosmic`'s `HeaderBar::view()` (`src/widget/header_bar.rs`) unconditionally appends `self.window_controls(space_xxs)` to `end` (the right side) using `window-{minimize,maximize,close}-symbolic` glyphs.

- **GTK / libadwaita / Electron / Chrome apps** already respect `org.gnome.desktop.wm.preferences button-layout` (which Subtract Settings automatically updates to `'close,minimize,maximize:'` when Traffic Lights are enabled, paired with the `MacTahoe-Light` / `MacTahoe-Dark` GTK theme).
- **Subtract Settings** renders native left-side traffic lights (both **Full Color** and **Mono → Color on Hover**) directly in `header_start()` while hiding the default right-side buttons (`core.window.show_{close,minimize,maximize} = false`).
- **Stock COSMIC apps** (`cosmic-files`, `cosmic-term`, `cosmic-settings`, `cosmic-store`, `cosmic-edit`) statically link `libcosmic`, so giving them left-side traffic lights globally requires a small upstream option in `libcosmic` (`com.system76.CosmicTk/v1/window_controls_style` or `header_controls_placement`).

### Reference Patch
See [`libcosmic-traffic-lights.patch`](./libcosmic-traffic-lights.patch), a design sketch targeting `pop-os/libcosmic` (`src/widget/header_bar.rs` around commit `009fb9d`). It references configuration APIs that still need implementation; it is not applied or compiled by the installer. Shipping this feature requires implementing and testing those APIs and rebuilding affected statically linked applications.

It introduces:
- Left placement (`start.insert(0, ...)`) when a left-aligned traffic-light preference is active.
- Standard macOS order: **Close (`#FF5F56`) → Minimize (`#FFBD2E`) → Maximize (`#27C93F`)**.
- Optional **Monochrome Idle → Color on Hover** mode to preserve Subtract's calm monochrome aesthetic until the pointer approaches the controls.

---

## 2. User-Space Symmetric Dock Applets (`cosmic-applets-symmetric-dock.patch`)

### Why
Stock `cosmic-app-list` and `cosmic-panel-button` compute dock icon hover tiles from `PanelSize::get_applet_shrinkable_padding()` and `get_applet_padding()` (e.g. `17px` horizontal × `13px` vertical around `64px` icons at `Custom(92)` -> an asymmetric `98×90px` box) and round them using `corner_radii.radius_xl`.

`cosmic-applets-symmetric-dock.patch` (targeting `pop-os/cosmic-applets` commit `cb3ea91`) applies only when an applet is hosted on `PanelType::Dock` (leaving the Top Panel untouched):
- Tight, symmetric 1:1 square padding (`~11%` of icon size, clamped `6..=8px`, e.g. `7px` on all 4 sides around `64px` icons -> `78×78px` square tile with the running indicator dot seated inside the bottom margin).
- Uses `corner_radii.radius_s` (`12px` in Subtract's default preset) for crisp rounded-square hover tiles that nest concentrically inside a `4px`-padded, `16px`-rounded floating dock (`12 + 4 = 16px`).

Installed purely in user space (`~/.local/bin/subtract-cosmic-*` + `# Managed by subtract-apply` desktop overrides in `~/.local/share/applications/`) via `make install-dock-applets-user && make apply`. Zero `/usr/bin` files are touched and `subtract-revert` restores stock COSMIC applets immediately.

---

## 3. Optional Future Upstream Proposal: Frosted Sidebar Split

MacTahoe / macOS Tahoe windows render the left navigation sidebar as a slightly deeper translucent glass pane separated from the primary content canvas by a 1px hairline divider (`divider` with ~10–15% alpha).

In `libcosmic`, `nav_bar::nav_bar` renders inside a `Container::Primary` / `NavBar` container. Adding an optional translucent sidebar background tint in `cosmic-theme` (`Theme::nav_bar_opacity` or reusing `frosted_surface_alpha`) would let all COSMIC apps gain a true split-pane Tahoe glass sidebar without per-app changes.
