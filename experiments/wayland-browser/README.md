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

Set `SUBTRACT_LATENCY_TRACE=1` on the native client to log click-to-present
timings. The trace pairs a left-click with the next window update submitted
to Metal, and a right-click with the next popup update. Test with isolated
clicks on a settled window. The display's refresh adds time after submission.
Set `SUBTRACT_LEGACY_FRAMES=1` to compare the full-frame protocol.
