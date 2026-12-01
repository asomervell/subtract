# Remote desktop installation and acceptance checks

For the later GPU/video results and proposed split between remote execution and
Mac rendering, read the [remote rendering handoff](../REMOTE_RENDERING_HANDOFF.md).
The GPU experiment section below describes the Linux profile and its remaining
acceptance work; it is not a record of a Mac-GPU implementation.

On a dedicated Ubuntu/COSMIC desktop user with sudo access:

```sh
curl -fsSL https://subtractos.com/install.sh -o install.sh
bash install.sh --remote
```

`--remote` is opt-in. The entire display path uses Wayland:

```text
Screens / VNC viewer → SSH → WayVNC → headless Sway host → COSMIC Wayland desktop
```

The host supplies a virtual output and native remote input on GPU-less machines;
COSMIC remains the visible desktop. Sway's Xwayland support is disabled, and
COSMIC runs with `WINIT_UNIX_BACKEND=wayland` and `COSMIC_DISABLE_XWAYLAND=1`.
Neither Xvnc nor Xwayland is started. Native Wayland applications work; X11-only
applications are deliberately unsupported in this remote profile.

VNC binds to loopback and is protected by the SSH tunnel. Setup does not change
cloud security groups, firewalls, or SSH authentication. Use a dedicated remote
desktop user; sharing its user bus with a physical COSMIC session is not supported.

The default is 1920×1200 at 1× scale with a maximum VNC update rate of 30 fps.
This is a responsiveness-first profile for CPU-rendered cloud instances without
a GPU. `--fps=15|24|30|60` selects another update cap. The remote profile preserves
the dock's auto-hide preference rather than forcing it to remain visible.

Remote startup disables COSMIC frosted-glass effects in both Light/Dark themes
and their builders. On the T4 GPU validation desktop, overlapping windows flashed
out during maximize/restore with these effects enabled. Disabling blur retained
GPU rendering and hardware video encoding while eliminating that failure in the
recorded workload. Original values are saved beside the theme entries with a
`.before-subtract-remote` suffix. Other theme colors and geometry are preserved.
For a native redraw stress workload, run
`python3 scripts/benchmark_remote_render.py --require-gpu --window-stress --seconds 90`
from inside the desktop, with another application open behind it. Judge delivered
frames separately from the application's draw-callback counter.

Forward TCP 5901 through SSH:

```sh
ssh -N -L 5901:127.0.0.1:5901 USER@SERVER
```

Connect your viewer to `127.0.0.1:5901`. The generated VNC password is stored in
`~/.config/subtract/remote/credentials.txt`, readable only by that user. The classic
VNC password is eight characters; SSH provides transport encryption. No
credentials are committed or printed by the installer.

Clients may negotiate a username-based method automatically (including Apple
Diffie-Hellman), even when legacy VNC password authentication is also offered.
For these methods, use the dedicated desktop account name (for example `ubuntu`)
with the same generated **VNC password**. This is independent of the SSH login.

## Lifecycle

```sh
subtract-remote status
subtract-doctor
subtract-remote remove
```

Removal stops the service and removes its unit. It retains credentials and desktop
preferences. `subtract-revert` remains a theme rollback and does not unexpectedly
disconnect remote access. Re-running setup preserves the VNC password and existing
custom shortcuts. Changes to the startup scripts take effect on the next service
restart. Do not restart while you have unsaved work.
Upgrading a managed X11 remote session stops it and starts the native Wayland
replacement. Save work before upgrading. The dedicated remote profile disables
display sleep and automatic suspend, preserving previous values in backup files.

## HiDPI and sharp text

The remote output must contain enough **physical pixels**, not a 1× desktop
stretched by the viewer. For a 1512×925 logical workspace on a 2× Retina display:

```sh
bash install.sh --remote --scale=2 --geometry=3024x1850
# Or configure an already installed Subtract system:
subtract-remote setup --scale 2 --geometry 3024x1850
```

The remote helper applies 200% COSMIC scaling and reapplies it after native host
output resizes. Match the physical framebuffer to the viewer's backing pixels. Resampling
to an arbitrary fractional window size can still soften text; the installer cannot
force a remote client's rendering or compression settings.

Change size and scale without restarting the desktop:

```sh
subtract-remote resize --geometry 3024x1986 --scale 2
subtract-remote resize --geometry 2304x1512 --scale 1.5
subtract-remote resize --geometry 1920x1200 --scale 1
```

The 150% profile gives a 1536×1008 logical desktop while rendering about 42% fewer
physical pixels than 3024×1986. It trades native Retina sharpness for less rendering,
capture and encoding work; it does not guarantee a particular frame rate.
Supported scales are 100%, 125%, 150%, 175% and 200%.

Sizes are physical pixels; the helper saves the selection for subsequent starts.
The virtual host refreshes at least 60 Hz independently of the VNC update cap,
avoiding an extra frame delay when capture and rendering run at the same rate.
The private runtime acknowledges a client-driven resize after the framebuffer
actually changes, using the standard RFB success status. A viewer must advertise
ExtendedDesktopSize and send SetDesktopSize for automatic window following.
The command above also works independently of client resize requests. A viewer
that sends logical rather than Retina pixel dimensions may still require an
explicit size to retain the desired 2x desktop scale.
Screens' High Performance dynamic/Retina controls require a macOS server.

For **Screens 5**, edit the connection and select **Controls**. For responsiveness,
set **Compression** to **Always On**, including when using a localhost SSH tunnel.
**Never** prioritizes sharpness and can increase traffic. The High Performance/Retina
display controls apply to compatible
Mac servers, not this Linux VNC server. Start with the default 1920×1200 profile
when latency matters. For a lossless TigerVNC connection, disable JPEG and automatic
quality reduction (`NoJPEG=1 FullColor=1 AutoSelect=0`), and use a Retina-capable build.
For faster TigerVNC updates, use Tight encoding, allow JPEG, and start with quality
6 and compression level 1. The stock macOS 1.16.2 application declares
`NSHighResolutionCapable=false`; increasing server resolution cannot fix that
client's low-resolution backing surface.
Neither turning up JPEG quality nor enlarging fonts can recover missing pixels.

Sources: [Screens image quality settings](https://help.edovia.com/en/screens-5/features/images-quality)
and [Screens High Performance requirements](https://help.edovia.com/en/screens-5/features/high-performance-screen-sharing).

## GPU experiment (hardware validation pending)

The default renderer remains `software`. Existing profiles without a renderer
file also retain that behavior. On a dedicated Ubuntu NVIDIA test host, install
the source version of Subtract containing this option, then run:

```sh
sudo bash scripts/prepare_gpu_host.sh
# Reboot after the graphics driver is installed, then log in again.
nvidia-smi
subtract-remote setup --renderer gpu --render-node /dev/dri/renderD128 \
    --geometry 3024x1986 --scale 2 --fps 60
```

The installer also accepts `--renderer=gpu` and `--render-node=...`. GPU mode
requires read/write access to the selected render device, selects the GLES2 host
renderer, and removes the llvmpipe/software overrides from COSMIC. It refuses a
missing render device and disables wlroots' software GLES fallback. A valid
device is a prerequisite, not proof of GPU rendering: inspect renderer logs and
run the application probe before claiming success. Reconfiguring an already
running service requires a restart to change renderer.
The explicit GPU profile opts into Sway's unsupported-driver mode for NVIDIA;
this remains a test profile until validated on the target driver and hardware.

The private WayVNC runtime 0.10.2-3 enables GBM and DMA-BUF capture support, and
the explicit GPU profile requests it with WayVNC's `--gpu` option. This
does not establish zero-copy capture or hardware encoding; VNC still negotiates
the viewer's supported encodings. COSMIC is still nested in the headless host,
and its current winit output timing remains 60 Hz. Raising the VNC cap cannot
prove a higher desktop rendering rate.

Run `scripts/benchmark_remote_render.py --require-gpu` from a terminal inside the
COSMIC session. It reports the GL renderer, physical drawing dimensions and
application draw callbacks. The test exits unsuccessfully for a software
renderer. It does **not** measure displayed client fps, capture, encoding or
network latency. Capture/encode timing and Moonlight client statistics must be
collected separately at the same geometry before comparing transports.

Acceptance sequence: one accelerated full-resolution desktop; input and text
quality checks; hardware-encoded interactive streaming; then 2/4/8 independent
sandbox sessions sharing one GPU. Record each session's active and idle load,
GPU memory, renderer/encoder utilization, client fps and latency. Container
device sharing provides no fixed percentage of GPU time. No GPU performance,
streaming or sandbox-density result has been established yet.

## Search and modifier keys

COSMIC's default search shortcut requires a **press and release** of Super.
The headless Wayland host gives the fullscreen COSMIC window keyboard focus.
The display tracker primes its initial focus/redraw using native host IPC.
A viewer's sticky modifier control may only press or hold the key. Test both key
events with the actual client rather than declaring success because a server
process is running. The remote profile also adds **Ctrl+Alt+Space**, unless that
combination already has a custom assignment. This avoids dependence on a macOS
Command/Super mapping. The remote profile never remaps every Alt or Command key.

## Remote runtime packages

For remote setups, the installer downloads a `subtract-wayvnc_*_<arch>.deb`
release asset. It bundles WayVNC 0.10.2, NeatVNC 1.0.4 and AML 1.0.0 in
`/opt/subtract/wayvnc`, without replacing distribution libraries. This version
supports legacy VNC password authentication for clients such as Screens, while
SSH provides encryption. Its configuration is private and its listener stays on
`127.0.0.1:5901`.

If a matching runtime asset is unavailable, `subtract-remote setup` builds and
installs this package using `scripts/build_wayvnc_deb.sh --install`. Source builds
require development tools; release assets avoid those tools on deployed images.

## Window controls: actual scope

The GTK theme and `org.gnome.desktop.wm.preferences button-layout` can affect GTK
client-side titlebars. Subtract Settings implements its own left-side controls.
The package explicitly depends on the `gsettings` command and desktop schemas;
minimal server images may otherwise silently skip the GTK button layout.
Stock COSMIC applications use statically linked libcosmic header bars; neither
GTK CSS nor a new installer setting can move or recolor those buttons. The
reference patch under `patches/` is not applied by this installer and is not a
complete shipping toolkit change. Universal native traffic lights require a
supported libcosmic implementation **and rebuilt application packages**. Chrome's
own titlebar can also ignore system decorations; test its system-titlebar mode
separately. The installer must not claim that these different paths all passed.

## Browser and dock readiness

`subtract-apps --repair` checks XDG desktop entries and their executable targets.
Missing Chrome is replaced with an already installed Chromium or Firefox, when
available; otherwise its pin is removed. Existing pins are backed up before
repair. A `.desktop` file alone is not proof that its executable exists. This
check never downloads or runs a browser. Browser installation should be an
explicit choice and use a package actually available for the machine's architecture.

## Release acceptance on a clean image

Before publishing a release, test supported ARM64 and AMD64 images, not only the
machine on which the theme was developed:

1. Run the normal installer and the optional remote profile separately.
2. Run `subtract-doctor`; authenticate from a real VNC client.
3. Resize the viewer twice and verify that both the top panel and bottom dock fit.
   For the HiDPI profile, also verify that `cosmic-randr list` reports 200% and the
   physical framebuffer is twice the intended logical dimensions. Inspect text
   through the actual client with compression disabled, not just a server screenshot.
4. Test Super press/release and Ctrl+Alt+Space; search for and launch an application.
5. Launch every default dock pin. Verify a clean image with no Chrome produces no
   orphan Chrome pin. Check that hidden user desktop overrides take precedence.
6. Exercise close, minimize, maximize, and restore in Subtract Settings, a GTK app,
   a stock COSMIC app, and the selected browser; record each toolkit's actual support.
7. Disconnect/reconnect, restart the service, and reboot. Confirm one compositor
   remains, the password is preserved, no public VNC listener is created, and the
   same input and resize checks still pass.

Unit tests cover desktop resolution and configuration preservation. They do not
replace these graphical, authentication, or reboot acceptance checks.
