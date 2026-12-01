# Wayland browser prototype

A Linux container runs a headless Smithay compositor and two native Wayland
processes, **Notes** and **Reference**. They submit shared-memory buffers to
Smithay. Pixman renders each window and popup into its own PNG, and Axum sends
changed images and window metadata over a WebSocket. The Rust/WASM client
arranges the images in the browser and forwards application input.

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
running session. This experiment does not measure application rendering on the
Mac GPU, network latency, or Retina throughput.

A native macOS client could use the same snapshots, images, and input messages.
It would present each toplevel in an AppKit window, draw with Metal or wgpu, and
keep popups attached to their parent window. Smithay and the Linux Wayland
socket would stay in the container.
