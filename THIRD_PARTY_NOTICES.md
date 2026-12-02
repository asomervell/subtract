# Third-party licenses and source

The root [Apache-2.0 license](LICENSE) covers original Subtract code,
configuration, documentation, and artwork, except where identified otherwise.
It does not relicense Ubuntu, Pop!_OS, COSMIC, third-party themes, fonts,
application logos, or other upstream material. Original authors retain their
copyrights. A dependency's presence does not make the whole operating system
Apache-licensed.

## Components integrated by this repository

| Component | Upstream license | Integration and source |
| --- | --- | --- |
| libcosmic | MPL-2.0 | Used by Subtract Settings. The current settings lockfile selects [009fb9d4138f25615122c4ccc42d025472da9cdd](https://github.com/pop-os/libcosmic/tree/009fb9d4138f25615122c4ccc42d025472da9cdd). The proposal in `patches/libcosmic-traffic-lights.patch` modifies MPL-covered source and remains under MPL-2.0. See [license](LICENSES/MPL-2.0.txt). |
| libcosmic in the seamless workspace | MPL-2.0 | The ARM64 COSMIC workspace rebuilds the pinned System76 Editor, Files, and Terminal source packages. [Header inset and frosted background patch](experiments/wayland-browser/cosmic/toolkit/header-inset.patch), based on [be7937d](https://github.com/pop-os/libcosmic/tree/be7937d5c2495d002311709d0e68c3f8f845265a), and [build recipe](experiments/wayland-browser/cosmic/toolkit/build-apps.sh). See [license](LICENSES/MPL-2.0.txt). |
| COSMIC Icons | CC BY-SA 4.0 | [COSMIC Icons by System76](https://github.com/pop-os/cosmic-icons) supplies the fallback toolkit icons in the Linux workspace. The container installs the upstream package and includes its copyright and license information. |
| cosmic-applets | GPL-3.0-only | The optional dock applets derive from [cb3ea91](https://github.com/pop-os/cosmic-applets/tree/cb3ea91), modified by `patches/cosmic-applets-symmetric-dock.patch`. The patch and resulting applets remain GPL-3.0-only. See [license](LICENSES/GPL-3.0.txt). |
| MacTahoe icon and cursor themes | GPL-3.0 | `subtract-icons` uses [839848b9a8a38a92a6936e30c4abe35cc6f2546d](https://github.com/vinceliuice/MacTahoe-icon-theme/tree/839848b9a8a38a92a6936e30c4abe35cc6f2546d). Glass variants derived from these assets retain the upstream GPL terms. The Python transformation tool is original Subtract code; that does not change the license of transformed artwork. See [license](LICENSES/GPL-3.0.txt) and upstream notices. |
| MacTahoe GTK theme | MIT | The optional GTK installer downloads themes from [vinceliuice/MacTahoe-gtk-theme](https://github.com/vinceliuice/MacTahoe-gtk-theme). Preserve its [WhiteSur Developers copyright and MIT notice](LICENSES/MacTahoe-MIT.txt). The installer currently follows upstream `main`; inspect the exact downloaded version before redistributing it. |
| WayVNC 0.10.2 | ISC | [Source](https://github.com/any1/wayvnc/tree/v0.10.2), [copyright and license](LICENSES/WayVNC-ISC.txt). Built into the optional private VNC runtime. |
| NeatVNC 1.0.4 | ISC | [Source](https://github.com/any1/neatvnc/tree/v1.0.4), [copyright and license](LICENSES/NeatVNC-ISC.txt). Modified by `patches/neatvnc-async-resize.patch`; preserve the upstream notice with modified copies. |
| AML 1.0.0 | ISC | [Source](https://github.com/any1/aml/tree/v1.0.0), [copyright and license](LICENSES/AML-ISC.txt). Built into the optional private VNC runtime. |
| Smithay 0.7.0 | MIT | [Source and license](https://github.com/Smithay/smithay/tree/v0.7.0). The Wayland browser prototype uses its compositor library with the Pixman renderer. |
| font8x8 0.3.1 | MIT | [Source and license](https://docs.rs/crate/font8x8/0.3.1/source/LICENSE). The Wayland demo apps draw text with its bitmap glyphs. |
| wgpu 30.0.2 | MIT OR Apache-2.0 | [Source and licenses](https://github.com/gfx-rs/wgpu/tree/v30.0.2). The native Mac client uses its Metal backend. |
| winit 0.30.13 | Apache-2.0 | [Source and license](https://github.com/rust-windowing/winit/tree/v0.30.13). The native Mac client uses its AppKit window and event APIs. |
| Wland | MPL-2.0 for `wlandr` and `wland.wasm`, MIT for the browser SDK | The optional Wland experiment uses the release built from [0023837](https://github.com/pithings/wland/tree/002383796c74597894915157484431dd4afdf1f0) with a browser presenter correction for transparent Wayland buffers. The image includes its [license and notice](https://github.com/pithings/wland/blob/002383796c74597894915157484431dd4afdf1f0/LICENSE) at `/app/web/vendor/wland/LICENSE`. |
| foot | Expat, CC-BY-SA-4.0 for the packaged icon | Native Wayland terminal installed from Debian Bookworm in the optional Wland image. See [upstream source](https://codeberg.org/dnkl/foot) and `/usr/share/doc/foot/copyright` in the image. |
| Docker seccomp profile | Apache-2.0 | `experiments/wayland-browser/deploy/chromium-seccomp.json` adapts the [Moby Profiles default seccomp profile at a0fa708](https://github.com/moby/profiles/blob/a0fa70805f742f7da15b367770d802ea2a86c68b/seccomp/default.json) to permit Chromium's namespace sandbox inside the COSMIC containers. See the [upstream license](https://github.com/moby/profiles/blob/a0fa70805f742f7da15b367770d802ea2a86c68b/LICENSE). |
| Firefox ESR | MPL-2.0 and bundled component licenses | The seamless COSMIC images install Firefox ESR from the [signed Mozilla APT repository](https://support.mozilla.org/en-US/kb/install-firefox-linux). Firefox provides component notices in `about:license`. |
| Oh My Pi v19.4.0 | MIT | The optional COSMIC images install the [upstream release binary](https://github.com/can1357/oh-my-pi/releases/tag/v19.4.0) and the project's collaboration-app icon. The [upstream license](https://github.com/can1357/oh-my-pi/blob/v19.4.0/LICENSE) is included at `/usr/share/doc/oh-my-pi/copyright`. Run `omp --license` for bundled dependency notices. |
| Grok Bot 1.4.0 | Proprietary | The optional COSMIC images download the unmodified `.deb` from the [vendor's Linux release service](https://docs.x.ai/grok-bot/deployment) at build time. Bundled files, including the application icon and Electron license notices, retain their upstream terms. |

These entries describe the directly integrated components, not an exhaustive
license inventory of every transitive Rust dependency or Ubuntu package.
`settings/Cargo.lock`, upstream manifests, and the installed distribution's
package copyright files identify additional dependencies and their terms.

## Redistributing builds

Include Subtract's `LICENSE` and `NOTICE`, and preserve each included component's
copyright, attribution, and license notices. Follow the applicable source
requirements as well:

- For GPL-covered dock applets and derived icon assets, supply the corresponding
  source, including the applicable upstream revision, modifications, and build
  instructions, using a distribution method allowed by GPLv3 section 6. A link
  to this repository alone does not contain all upstream source.
- For MPL-covered libcosmic code and modifications, keep covered source under
  MPL-2.0 and tell recipients how to obtain that source. Original Subtract
  Settings files may remain Apache-2.0.
- Keep MIT and ISC copyright and permission notices with redistributed copies.

A binary release needs its own dependency notices and source distribution;
this document is not a substitute for those release artifacts. Do not describe
all bundled packages as Apache-2.0 or remove upstream license notices.

## Names, logos, and wallpapers

Third-party product names and application logos identify their respective
products and do not imply endorsement. Apache-2.0 does not grant third-party
trademark rights. The optional GTK installer also downloads upstream wallpapers;
verify rights for those individual assets before including them in a separate
redistribution. A repository's software license alone does not establish rights
to third-party artwork included there.
