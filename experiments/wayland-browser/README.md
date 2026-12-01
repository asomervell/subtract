# Wayland browser prototype

A Linux container runs a headless Smithay compositor and two native Wayland
processes, **Notes** and **Reference**. They submit shared-memory buffers to
Smithay. Pixman renders each window and popup into its own pixel buffer, and
Axum sends image updates and window metadata over a WebSocket. The Rust/WASM
client arranges the images in the browser and forwards application input.

## Run on macOS

From the repository root, with Docker using a Linux engine:

```sh
docker build -t subtract-wayland-browser experiments/wayland-browser
docker run --rm --init --name subtract-wayland-proof \
  -p 127.0.0.1:8787:8080 subtract-wayland-browser
```

Open <http://127.0.0.1:8787/> in Chrome. Drag either title bar, open **Menu** in
Notes, and choose **Add one**. Each **Add** button changes its own app's counter.
Reload the tab to recover both windows, their positions, and their counters.
Wayland processes and counters live in the container. The browser stores window
positions in the tab's session storage.

To use another Linux host, run the same Docker commands there and forward its
loopback port from your Mac:

```sh
ssh -N -L 127.0.0.1:8787:127.0.0.1:8787 user@linux-host
```

The prototype uses a single Wayland seat and gives input control to the most
recent browser connection. Keep the published port on loopback. The WebSocket
requires a matching loopback Origin, and SSH handles access for a remote host.

## Run the native Mac client

Keep the Linux container running. From the repository root on a Mac with Rust
and the Xcode command-line tools, build and open the app bundle:

```sh
./experiments/wayland-browser/native/build-app.sh
open 'experiments/wayland-browser/native/target/Subtract Workspace.app'
```

The app defaults to `http://127.0.0.1:8787`. If your SSH tunnel uses a
different local port, pass it when opening the app:

```sh
open 'experiments/wayland-browser/native/target/Subtract Workspace.app' \
  --args --endpoint http://127.0.0.1:9876
```

Notes and Reference open as separate AppKit windows. Drag their title bars
independently. Open **Menu** in Notes and choose **Add one**, then quit with
Command–Q and reopen the app. The same Wayland processes supply their current
counters, and the Mac restores the positions saved at quit. Either frontend can
view the running session. The most recent connection controls the seat.

Apps that draw their own window chrome keep it in the native client. The
compositor crops the image to the Wayland window geometry, which excludes
shadow margins. When you copy plain text or a link from an app in the active
native session, the text becomes available to paste on the Mac.

For runtime checks, pass the app's executable to
`experiments/wayland-browser/native/tests/verify-runtime.sh`. The script checks
AppKit and Metal linkage, reports the running Linux process IDs, and checks the
container for X11 and XWayland. Run it before and after a client restart to
compare the Linux process IDs.

## Verify

With the container running, use Node.js and an installed Chrome on macOS:

```sh
cd experiments/wayland-browser/tests
npm ci
npm test
```

The smoke test checks that both windows can move independently, the Wayland
popup receives input, app state and window positions survive a reload, and
keyboard input still reaches the selected app afterwards. Set
`SUBTRACT_WAYLAND_URL` if you forward a different port.

The compositor uses Smithay 0.7.0 with its default features disabled. The image
runs with Wayland sockets and shared-memory buffers. It contains neither an X11
server nor XWayland.

## Rendering boundary

Window movement and stacking happen in the browser without a server round trip.
Application drawing happens in Linux, so the browser receives per-window PNGs
over JSON WebSocket messages. The prototype uses two small custom Wayland
applications and a fixed-size presentation. A compositor restart ends the
running session.

The native client requests binary image updates. A worker compares 128×128
pixel regions and compresses only the changed regions as PNGs. The server
sends all regions on connect or resize. The native client decodes images off
its input loop and uploads the changed regions to existing wgpu textures. It
uses Metal to draw each toplevel and its popups in an AppKit window. A client
or server from before region support can still exchange full-window PNGs.

Current native clients acknowledge binary updates after reading them from the
socket. The server keeps at most four packets or 512 KiB in flight. A larger
update waits for an empty queue and travels alone. While it waits, the server
keeps the latest captured state and computes the next delta from what it
actually sent. Use `SUBTRACT_FRAME_CREDIT=0` on the Mac to test the prior queue
behavior against the same server.

Set `SUBTRACT_LATENCY_TRACE=1` on the native client to log click-to-present
timings. The trace pairs a left-click with the next window update submitted
to Metal, and a right-click with the next popup update. Test with isolated
clicks on a settled window. The display's refresh adds time after submission.
Set `SUBTRACT_LEGACY_FRAMES=1` to compare the full-frame protocol.

For a scroll trace, launch the signed Mac app against your local container.
Quit any other Subtract Workspace client for that endpoint first with
Option–Command–Q so the trace client owns the Wayland input seat.

```sh
trace=$(mktemp "$HOME/Desktop/Subtract-scroll.XXXXXX")
printf '%s\n' "$trace"
SUBTRACT_LATENCY_TRACE=1 \
  'experiments/wayland-browser/native/target/Subtract Workspace.app/Contents/MacOS/subtract-workspace' \
  --endpoint http://127.0.0.1:19411 2>>"$trace"
```

Pause briefly, then scroll in one app for 10–15 seconds. Quit the Mac client
and attach the trace. It records wheel input queueing, frame arrival and Metal
submission cadence, tile decoding and upload, and bytes. The current client
requests matching frame IDs and Linux timing for that connection. Save the
container log for the same run, and keep the app content and logical dimensions
fixed when comparing runs.

```sh
docker logs --since 5m "$container" 2>&1 | grep 'wayland_trace_' > linux-scroll.log
python3 experiments/wayland-browser/tests/trace-scroll.py linux-scroll.log "$trace"
```

Linux records input receipt and dispatch, the next candidate Wayland commit,
paint, encode, and socket send. A candidate commit can include unrelated app
drawing. Socket send completion marks the handoff to the socket. The tool joins
frame IDs to compare the Linux send cadence with Mac arrival cadence without
comparing wall clocks. It reports bounds for delivery delay when matched traffic
in both directions gives a consistent clock offset range.

For the Tailscale relay path, use the hop-trace launcher to capture the
loopback relay and native app in a single Mac log. Use the matching build Mac
relay log as the third input.

```sh
python3 experiments/wayland-browser/tests/trace-scroll.py linux-scroll.log "$trace" \
  --relay-log build-relay.log
```

Both relays timestamp the return of the read and write that carry the final
byte of a traced frame. The report shows how much adjacent frame spacing
changes at each socket hop. The Tailscale interval includes the sending and
receiving hosts’ socket queues, and the final interval includes the M5’s
loopback socket and its native WebSocket reader.

## Draw an app on the client

The optional Scene Editor runs its document, input, and layout in the Linux
container. It submits rectangles and fixed-cell ASCII glyph runs through a
Wayland extension. The native client draws those commands on Metal. Rust/WASM
draws the same commands into a browser canvas at the display's pixel scale.
Notes and Reference keep their existing pixel surfaces in the same session.

```sh
docker run --rm --init --name subtract-scene \
  -e WAYLAND_BROWSER_SCENE_ONLY=1 -p 127.0.0.1:8790:8080 subtract-wayland-browser
open 'experiments/wayland-browser/native/target/Subtract Workspace.app' \
  --args --endpoint http://127.0.0.1:8790
```

Click the editor to type, scroll with the wheel or trackpad, or resize its
native window. Reconnecting to the same container restores the running
document in either client. Open <http://127.0.0.1:8790/> for the browser.

`WAYLAND_BROWSER_SCENE_ONLY=1` gives the editor a blank Wayland backing and
skips rendering and encoding its pixels on Linux. For a comparison using the
same document and drawing commands, start the container with
`WAYLAND_BROWSER_SCENE=1` instead. Then set `SUBTRACT_LEGACY_SCENES=1` on the
native client to request its PNG rendering. The experiment adds a drawing
path for applications that submit these commands. The Wayland image path
continues to handle ordinary Qt, GTK, and Electron app buffers.

Run the browser editor smoke with
`SUBTRACT_SCENE_URL=http://127.0.0.1:8790 npm test -- scene.spec.mjs` from
`experiments/wayland-browser/tests`. It checks HiDPI output, typing, scrolling,
reconnect, a resize that spans multiple Wayland requests, and the absence of
pixel frames for the editor.

## Run the Wland browser shell

Wland presents the Editor and foot terminal as separate windows inside the
Subtract browser shell. The app switcher raises either window. The container
starts both Wayland processes once and retains their buffers and input state
when the tab reloads.

```sh
docker build -f experiments/wayland-browser/wland/Dockerfile \
  -t subtract-wland experiments/wayland-browser
docker run --rm --init --name subtract-wland \
  -p 127.0.0.1:8791:8080 subtract-wland
```

Open <http://127.0.0.1:8791/>, edit a line, and reload the tab. For a remote
container, forward the loopback port over SSH or a private tunnel. The image
runs Wland with `--profile session --xwayland off`. The Wayland protocol core
stays in the container for reconnect, and Wland presents the window surfaces
in the browser. A container restart ends the running apps.

Run `SUBTRACT_WLAND_URL=http://127.0.0.1:8791 npm test -- wland.spec.mjs` from
`experiments/wayland-browser/tests` to check the switcher, retained window and
session IDs, and unsaved text after reload.

### Keep the workspace on a Linux host

Run Compose on the Linux machine that will hold the apps and files. The Wland
workspace starts by default. Add the `native` profile to run the Smithay
workspace with the drawing-command Editor and a foot terminal.

```sh
docker compose -f experiments/wayland-browser/deploy/compose.yml \
  --profile native up --build -d --wait
```

Each session gets its own Docker volume at `/workspace`. In the Subtract
workspaces, the Editor automatically saves `notes.md`, and the terminal starts
in that same directory. Keep the volumes when replacing the containers. This
editor accepts printable ASCII with LF newlines, up to 256 lines, 256 bytes per
line, and 7 KiB of text. Use the COSMIC app profile for general-purpose editing.

The Wland shell offers Paper and Stone, a dock, a window overview, and Tile and
Float layouts. Wland retains the running Linux apps across a tab reload. The
native client shows separate AppKit windows on macOS and Wayland windows on
Linux. The Mac client lists the remote app windows in its Window menu. Linux
needs a Vulkan driver and a running Wayland session. Install `wl-clipboard`
there to receive copied URLs and text.

```sh
cargo build --locked --release --manifest-path experiments/wayland-browser/native/Cargo.toml
./experiments/wayland-browser/native/target/release/subtract-workspace \
  --endpoint http://127.0.0.1:8787
```

To build a Mac bundle that can reopen from Finder using a specific relay port,
set `SUBTRACT_WAYLAND_DEFAULT_URL` when running `native/build-app.sh`. A launch
with `--endpoint` still takes precedence.

For another machine, forward the ports for the services you run. Open port
8791 in a browser for the Wland workspace or pass port 8787 to the native
client. The services publish on loopback.

```sh
ssh -N -L 8791:127.0.0.1:8791 -L 8787:127.0.0.1:8787 user@linux-host
```

The optional `cosmic` profile opens the official COSMIC Text Editor, Files,
Terminal, Grok Bot, and Oh My Pi as separate windows in the Subtract browser
shell on port 8792.
The `cosmic-desktop` profile on port 8793 runs the full upstream COSMIC session
and presents its desktop in the browser. The `cosmic-native` profile serves
the same apps as separate windows through the native protocol on port 8794.
Each Compose profile runs its own Linux session.
The browser’s Paper and Stone selector updates the Linux session theme, and the
native Mac client sends the system appearance to its own session. COSMIC apps
apply that setting to their content, and the Linux Settings portal supplies it
to Electron apps such as Grok Bot. Each client draws its own frosted dock with
app icons and provides left-side window controls.

The native COSMIC profile gives Wayland apps a 2× output. Smithay keeps
window, popup, and input coordinates in logical points and sends the backing
pixels as changed PNG regions. Use a current Mac client with this profile.
Wland takes its scale from the browser’s device pixel ratio. Editor, Files,
and Terminal paint translucent backgrounds in both seamless profiles. The
Mac and browser composite that transparency against their own backdrop.
Grok Bot and Oh My Pi control their own content opacity.

For integrated headers, the compositor tells the client when an app has
left room for the traffic lights. The Mac client extends each eligible
window's content under a transparent AppKit titlebar. Wland places its
buttons in the same part of the app header. Editor, Files, and Terminal use
their exact System76 source releases rebuilt with an opt-in libcosmic header
inset. Their menu widgets and popup anchors lay out beside the controls.
Grok Bot uses the space already built into its header. Full-bleed apps such
as foot get a conventional titlebar.

In the native Mac client, Command–Q requests that the active remote window
close, with any save confirmation handled by the Linux app. Option–Command–Q
quits the Mac client and leaves the Linux session running. Use the red button
to close a remote window from the browser.

In the native COSMIC preview, click an app in the Subtract Dock to focus its
window or reopen it in the existing Linux session. Apps advertised by the session
stay in the Dock and the **Apps** menu after every remote window is closed.
Click the Subtract Workspace icon in the macOS Dock to bring Subtract forward.

Seamless sessions ask cooperating Wayland and GTK apps to leave window
controls to the shell. The pinned Grok build retains three app-drawn controls
under server-side decoration. A shared policy covers those measured regions
and blocks their clicks. Menus use separate Wayland popup surfaces and remain
interactive. Additional apps with custom controls need their own verified
policy regions.

Grok Bot starts at its official welcome screen. Oh My Pi runs in a Wayland
terminal and opens its interactive interface without model credentials. For
example, to start the apps for the native client,
run the following and use port 8794 in its loopback endpoint.

```sh
docker compose -f experiments/wayland-browser/deploy/compose.yml \
  up --build -d --wait cosmic-native
```

To bundle the Grok Bot and Oh My Pi artwork along with the generated COSMIC
icons, run `native/build-app.sh` with `SUBTRACT_DOCK_ICON_ORIGIN` set to the
loopback URL of either running COSMIC apps profile.

### Clipboard, files, and Grok sign-in

Use Command–C and Command–V in a focused native window. **Sync Clipboard** in
the Mac app menu bridges plain text up to 256 KiB between the Linux clipboard
and the Mac pasteboard. It starts on. Set `SUBTRACT_CLIPBOARD_SYNC=0` to start
with sync off. The app reads the Mac pasteboard when you paste.

Use **File Transfer → Send File to Workspace…** to place a Mac file in
`/workspace/Transfer`. Put a file in that folder to retrieve it with
**File Transfer → Save Workspace File to Mac…**. A transfer supports one file
up to 32 MiB. Sending a file with an existing name leaves that file in place.

Set `SUBTRACT_LINUX_BROWSER=1` before starting the COSMIC apps profile to open
web links in Firefox ESR as a separate Wayland window. Run `subtract-firefox`
in COSMIC Terminal to open it directly. To sign in to Grok Bot, click
**Sign in** and continue in Firefox. To use Safari or Chrome on the Mac,
click Grok Bot’s **Copy link** after **Sign in**, then paste the link into your
Mac browser. Grok Bot polls for the sign-in result in the Linux session.

The full desktop disables XWayland and excludes its executable. Its stock
COSMIC compositor package still declares the upstream dependency in package
metadata. The Linux session holds the apps and files in all profiles.
