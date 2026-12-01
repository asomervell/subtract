# Subtract

**A calm, minimal, pointer-first UX layer on top of Pop!\_OS 26.04 (COSMIC).**

Subtract does not ask you to switch distros, maintain fragile shell patches, or learn a wall of tiling keybindings. It starts from a rock-solid **Pop!\_OS + COSMIC** foundation and *subtracts* visual noise, thick active borders, duplicate controls, and rough edges — packaged as a single, conflict-free `.deb` that you can undo in one command.

---

## Subtract from a Pop!\_OS foundation

### Option 1 — One command (recommended)

```bash
curl -fsSL https://raw.githubusercontent.com/asomervell/subtract/main/install.sh | bash
```

### Option 2 — Install the `.deb` directly

Download the latest `subtract_*_all.deb` from [Releases](https://github.com/asomervell/subtract/releases), then run:

```bash
sudo apt install ./subtract_*_all.deb && subtract-apply
```

### Option 3 — Build from source

```bash
git clone https://github.com/asomervell/subtract.git
cd subtract
make deb
sudo apt install ./dist/subtract_*.deb
subtract-apply
```

> **Log out and back in** once after applying so COSMIC panels, titlebars, and fonts fully refresh.

### Undo everything anytime

```bash
subtract-revert
```

### Headless servers and VNC

Use `bash install.sh --remote` on a dedicated desktop user to add a localhost-only
WayVNC session running COSMIC with software rendering. The headless host and
COSMIC both use Wayland; Xvnc and Xwayland are disabled. Connect through an SSH
tunnel; the installer does not open public VNC ports. See
[remote installation and acceptance checks](docs/remote-desktop.md) for setup,
keyboard shortcuts, lifecycle, and the limits of native traffic-light styling.
For a 2× Retina client, use `--remote --scale=2 --geometry=3024x1850` for a
1512×925 logical desktop, and disable lossy compression in the viewer.
The remote default is 1920×1200 at 1× and at most 30 fps for responsiveness on
cloud instances without a GPU. The Retina profile needs more rendering capacity.

Run `subtract-doctor` after installation. `subtract-apps --repair` removes orphan
dock pins or uses an already installed browser instead of pinning missing Chrome.

Released installers download a separate `subtract-icons_*_all.deb` containing the
finished MacTahoe base themes, cursors, and light/dark glass variants. Icon conversion
runs once in the release build instead of on every desktop or EC2 first boot.
Source developers can rebuild it with `make icons-deb`; the upstream asset revision
is pinned in `scripts/build_icons_deb.sh`, and its license is included in the package.

### AWS first-boot setup

Launch Ubuntu **26.04 LTS Minimal ARM64** with Subtract using the AWS CLI:

```bash
curl -fsSL https://subtractos.com/aws-minimal.sh -o aws-minimal.sh
bash aws-minimal.sh YOUR_KEY_PAIR YOUR_SUBNET_ID YOUR_SECURITY_GROUP_ID --region us-west-2
```

From a repository checkout, just run `bash aws-minimal.sh` with the same arguments.
The [launcher](aws-minimal.sh) uses a local [user-data script](aws-user-data.sh)
when available, or downloads it from `https://subtractos.com/aws-user-data.sh`.
Both scripts are published with the website by the Pages workflow.

Install and configure the AWS CLI first. Choose an existing key pair, a public
subnet with internet access, and a security group allowing TCP 22 from your IP.
The defaults are one `m7g.large` (2 vCPU, 8 GiB RAM), a 32 GiB encrypted gp3 root
disk, and required IMDSv2. Extra arguments are passed through to
`aws ec2 run-instances`, so you can append `--profile YOUR_PROFILE` or `--dry-run`.
AWS dry-run checks launch permissions without creating an instance; it returns a
`DryRunOperation` error on success and does not test first-boot installation.
An actual launch creates billable EC2/EBS resources. The AMI tracks Canonical's
current stable minimal image for this release.

Alternatively, paste [aws-user-data.sh](aws-user-data.sh) into **Advanced details
→ User data** when launching an Ubuntu instance yourself. It installs Subtract
and the remote desktop as `ubuntu` during the first boot. Use
`sudo cloud-init status --wait` over SSH to check
completion; AWS reachability checks can pass before installation finishes. Logs are
in `/var/log/cloud-init-output.log`, and success creates
`/var/lib/subtract-bootstrap.complete`.
On official EC2 images, the bootstrap uses Canonical's `ports.ubuntu.com` mirror
on ARM64, or the existing regional Ubuntu mirror for all suites on AMD64.
Ubuntu archive signature verification remains enabled.

Choose an SSH key pair and restrict TCP 22 to your IP. Retrieve the generated VNC
password over SSH, then use the tunnel shown in the remote desktop instructions.
This bootstrap tracks the published installer; bake a tested AMI when you need
faster or repeatable fleet launches. VNC stays on localhost; do not open TCP 5901
to the internet.

Your original `~/.config/cosmic` is automatically backed up on first apply (`~/.config/subtract-backups/initial`) and restored cleanly on revert. Removing the package (`sudo apt remove subtract`) restores all system-level defaults too.

---

## Why Subtract?

Most desktop customization *adds* — more widgets, more extensions, more chrome, more competing accents. We wanted the opposite:

- **Calm over spectacle:** Surfaces should stay quiet so your work carries the color.
- **Pointer-first, not tiling-first:** Pop!\_OS COSMIC is fantastic engineering, but many people coming from macOS want floating windows, click-to-focus, visible minimize/maximize buttons, and natural trackpad gestures out of the box.
- **Deterministic & maintainable:** Every COSMIC config, theme bundle, layout preset, and matte wallpaper is generated from a single source of truth ([`palette.json`](palette.json)) — no mystery dotfiles, no overwritten Pop!\_OS package files, zero `apt` conflicts.
- **Reversible by design:** Layering via `/usr/share/subtract` + `XDG_DATA_DIRS` and backed-up user configs means trying Subtract carries zero risk.

---

## Foundations

Subtract builds strictly on native Pop!\_OS & COSMIC primitives:

| Layer | Foundation |
| :--- | :--- |
| **OS & Desktop** | **Pop!\_OS 26.04 LTS (`resolute`)** · **COSMIC 1.11.0 (Wayland)** |
| **Color System** | **Paper & Architectural Stone + Monochrome Ink** — strictly zero blue cast and zero brown cast. Light default (**Subtract Paper** `#F7F6F2` / `#181817`) and dark mode (**Subtract Stone** `#141413` / `#F6F5F0`), with status colors reserved only for high-signal states. |
| **Glass & Geometry** | Native COSMIC Theme v2 frosted glass (`High2`), zero active-window border thickness (`active_hint: 0`), refined corner radii (`10.5px` medium), compact titlebars, and standard COSMIC spacing. |
| **Typography** | **Inter** for UI + **JetBrains Mono** for code/terminal (pulled automatically via package `Recommends`). |
| **Chrome & Layout** | Slim `XS` translucent top menu bar (Workspaces · Clock · System Tray) and compact `S` floating glass dock (Apps · Curated Favorites · Minimize) with zero duplicated buttons. |
| **Pointer & Trackpad** | Floating windows by default (`autotile: false`), click-to-focus, always-visible minimize & maximize controls, natural two-finger scrolling, Clickfinger right-click, and tap-to-click. |
| **Wallpapers** | Bespoke fine-grained cotton-paper (`subtract-paper.png`) and architectural-stone (`subtract-stone.png`) wallpapers generated cleanly with zero external image dependencies. |

---

## Built-in Apple Silicon / Parallels & ARM64 Polish

Running Pop!\_OS 26.04 ARM64 in **Parallels Desktop** on a Mac? Subtract detects Parallels and `arm64` automatically (leaving bare-metal `amd64` installs completely untouched):

- **Pixel-perfect 2× Retina HiDPI (`subtract-hidpi`):** Runs automatically on COSMIC login to lock `Virtual-1` to your exact native Retina `(preferred)` resolution at `200%` integer scale.
  - *One-time macOS Parallels setting:* **VM Configure → Hardware → Graphics → Resolution → Best for Retina display**, then reboot the VM.
- **Clean ARM64 COSMIC Store:** Automatically diverts Pop!\_OS's `amd64`-only AppStream catalog on `arm64` systems (survives `apt` upgrades and cleanly restores on `apt remove subtract`) so dead `amd64` entries like Slack/Discord no longer show up and error on install.
- **Crash-free native Wayland Chrome:** Automatically configures a user-level Chrome launcher override (`--disable-gpu`) on Parallels `virtio-gpu` so Google Chrome runs natively on Wayland at crisp 2× Retina without hitting the `zwp_linux_dmabuf` crash.

---

## Customizing & Developing

### Subtract Settings (Native COSMIC App)

Subtract ships with a native Rust/`libcosmic` companion app (**Subtract Settings**) for live-tuning Paper/Stone mode, frosted glass intensity, bar opacity, floating dock geometry, clock placement, smart auto-hide, pointer-first touchpad/window behavior, and safe apply/revert helpers.

- Installed automatically by `install.sh` from GitHub Releases (`subtract-settings_<version>_<arch>.deb`).
- Build & install locally from source (requires Rust + `pkg-config libxkbcommon-dev libwayland-dev`):

```bash
make settings               # Compile settings/target/release/subtract-settings
make install-settings-user  # Install to ~/.local/bin + COSMIC Launcher
make settings-deb           # Build dist/subtract-settings_<version>_<arch>.deb
```

### Theme & Config Pipeline

Everything flows from [`palette.json`](palette.json):

```bash
make build   # Regenerate COSMIC configs, Theme Bundles, Layout preset, wallpapers & preview.html
make apply   # Apply locally to ~/.config/cosmic (backs up original config first)
make revert  # Restore original COSMIC config
make deb     # Build dist/subtract_<version>_all.deb
```

Open `preview.html` in any browser after `make build` to inspect the Paper/Stone tokens and icon theme comparisons before packaging.

### Repository structure

```text
palette.json                   Single source of truth for colors, typography, glass & ergonomics
settings/                      Native libcosmic Subtract Settings companion app (Rust)
scripts/build_configs.py       Generates schema-exact COSMIC configs, theme bundles, layout & wallpapers
scripts/build_deb.sh           Packages theme/configs into subtract_<version>_all.deb
scripts/build_settings_deb.sh  Packages Subtract Settings into subtract-settings_<version>_<arch>.deb
bin/subtract-apply             Applies Subtract to the current user (with backup + Parallels polish)
bin/subtract-revert            Restores the pre-Subtract backup and removes user overrides
bin/subtract-hidpi             Locks Parallels virtual displays to 1:1 2x Retina on COSMIC login
install.sh                     One-command installer for Pop!_OS (installs both .debs)
```

---

## License

Original Subtract code is open source under the [Apache License, Version 2.0](LICENSE).
You may use, modify, redistribute, and build commercial products with it, subject
to the license conditions. Apache-2.0 includes an explicit contributor patent grant.
Copyright 2026 Andrew Somervell; see [NOTICE](NOTICE).

Upstream components and derived assets retain their own licenses, including
MPL-2.0 for libcosmic and GPLv3 for the patched COSMIC dock applets and MacTahoe
icon themes. See [third-party notices and source requirements](THIRD_PARTY_NOTICES.md).

Contributions are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md).
