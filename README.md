# Subtract

Research branch: start with [the remote rendering handoff](REMOTE_RENDERING_HANDOFF.md)
for the architecture discussion, test evidence, and build plan for another Mac.

**A beautiful, clean palette for your desktop. Built for software producers.**

Soft paper whites, deep stone grays, and clear typography across your windows, panels, and dock.

## Install

On Ubuntu 26.04 (ARM64 or AMD64), run:

```bash
curl -fsSL https://subtractos.com/install.sh | bash
```

The installer sets up the desktop and Subtract Settings. Log out and back in when it finishes.

## Your workspace

- **Paper and Stone:** light and dark themes with a matching palette across the desktop.
- **Readable type:** Inter for the interface and JetBrains Mono for code and terminal output.
- **Floating windows:** arrange your editor, terminal, and browser, with click-to-focus and visible window controls.
- **A compact dock:** keep your apps within reach.

Open **Subtract Settings** to change the theme, transparency, dock, clock, window behavior, and trackpad settings.

## Restore your previous setup

```bash
subtract-revert
```

The first apply backs up your desktop configuration. Revert restores that backup and removes Subtract's user overrides.

## Remote machines

See [remote desktop setup](docs/remote-desktop.md) for installation, VNC connections, display scaling, and performance limits.

For EC2, use the [AWS launcher](aws-minimal.sh) or [first-boot script](aws-user-data.sh).

## Development

Edit [`palette.json`](palette.json) to change colors, fonts, spacing, and layout.

```bash
make build   # Generate configs, themes, wallpapers, and preview.html
make apply   # Apply locally
make revert  # Restore the previous configuration
make deb     # Build a package
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for development checks and build dependencies.

## License

Original Subtract code is open source under the [Apache License, Version 2.0](LICENSE).
You may use, modify, redistribute, and build commercial products with it, subject
to the license conditions. Apache-2.0 includes an explicit contributor patent grant.
Copyright 2026 Andrew Somervell; see [NOTICE](NOTICE).

Upstream components and derived assets retain their own licenses, including
MPL-2.0 for libcosmic and GPLv3 for the patched COSMIC dock applets and MacTahoe
icon themes. See [third-party notices and source requirements](THIRD_PARTY_NOTICES.md).

Contributions are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md).
