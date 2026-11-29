# Remote desktop installation and acceptance checks

On a dedicated Ubuntu/COSMIC desktop user with sudo access:

```sh
curl -fsSL https://subtractos.com/install.sh -o install.sh
bash install.sh --remote
```

`--remote` is opt-in. It installs TigerVNC and Mesa software rendering, creates a
persistent COSMIC session, synchronizes the nested desktop with VNC resizes, and
imports the inner Wayland environment for D-Bus activated applications. It does
not install another desktop environment. It binds VNC to loopback and does not
change cloud security groups, firewalls, or SSH authentication. Use a dedicated
remote desktop user; sharing its user bus with a physical COSMIC session is not supported.

Forward TCP 5901 through SSH:

```sh
ssh -N -L 5901:127.0.0.1:5901 USER@SERVER
```

Connect your viewer to `127.0.0.1:5901`. The generated VNC password is stored in
`~/.config/subtract/remote/credentials.txt`, readable only by that user. The classic
VNC password is eight characters; SSH provides transport encryption. No
credentials are committed or printed by the installer.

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

## Search and modifier keys

COSMIC's default search shortcut requires a **press and release** of Super.
A viewer's sticky modifier control may only press or hold the key. Test both key
events with the actual client rather than declaring success because a server
process is running. The remote profile also adds **Ctrl+Alt+Space**, unless that
combination already has a custom assignment. This avoids dependence on a macOS
Command/Super mapping. The remote profile never remaps every Alt or Command key.

## Window controls: actual scope

The GTK theme and `org.gnome.desktop.wm.preferences button-layout` can affect GTK
client-side titlebars. Subtract Settings implements its own left-side controls.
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
