# Investigation and first builds

This is a proposed continuation, not a record of work already completed. The
purpose is to resolve the expensive uncertainty with a small real experiment.

## 1. Map one supported route before porting a desktop

Inspect the chosen upstream revisions and write down:

| Question | Required output |
| --- | --- |
| Where can a Linux application emit commands or a display list? | File/symbol references and the application path exercised |
| What can the Mac execute? | Actual backend, required API version, and unavailable features |
| What crosses the network? | Messages, resources, ownership, synchronization, and resize behavior |
| Can the Linux machine run without graphics hardware? | Renderer/driver evidence; identify every remaining remote drawing stage |
| Can native and browser clients share code? | Separate build/run results; a shared crate alone is not a browser proof |
| What application families are covered? | Explicit support table and fallback behavior |

Start with two bounded candidates: a toolkit-level experiment using libcosmic/Iced,
and a graphics-command route informed by Gfxstream. Inspect the actual Linux
sender and Mac backend before choosing one. A finding that a backend is missing
is useful; do not mask it with a software renderer and call it GPU remoting.

Keep source revisions and license boundaries in the notes. The settings lockfile
pins libcosmic at `009fb9d4138f25615122c4ccc42d025472da9cdd`; current upstream
may differ. Inspect the lockfile/toolchain before upgrading it.

## 2. Build a native Mac receiver and Linux sender

For the first implementation, use a native Rust/wgpu receiver with Metal if the
chosen route supports it. This is a proposal to reduce initial browser variables,
not a decision against the WASM version.

The smallest meaningful experiment has:

- A real application process on Linux, with editable text and scrollable content.
- A visible Mac window whose content is drawn through the selected local path.
- Input reaching the Linux process and a visible response tied to that event.
- Resize, close, reconnect, and resource lifetime behavior that can be reproduced.
- Logs proving the process locations and renderer names, plus network byte counts.

Use a small COSMIC/Iced app or another real toolkit app if needed to expose the
seam. An application-specific implementation is an honest narrow proof; label
it as such. It does not establish that an unmodified editor, browser, GTK app,
or arbitrary Linux application will work.

Begin over a local connection to debug protocol correctness, then use two machines.
A loopback-only test cannot establish network performance. A local animation
with a remote counter does not establish remote application rendering.

## 3. Make window ownership explicit

Prototype at least two independent surfaces before claiming local desktop control.
Test movement, overlap, focus, popup placement, resize acknowledgement, and
HiDPI pointer coordinates. Record which actions are immediate local shell work
and which wait for the application process.

Consider a split where the client owns visual window position and composition
while the server remains authoritative for application state. Define how
configure/acknowledgement messages reconcile size and scale. Do not make both
ends independently authoritative for the same state.

A per-window video implementation can test this shell design early. Keep its
remaining server rendering and encoder cost visible in the result. It is a
different boundary from graphics-command or toolkit remoting.

## 4. Try the browser separately

Once the native path works, assess a WASM/WebGPU receiver sharing the protocol
and suitable renderer code. Record browser, OS, adapter, API support, and actual
backend. Verify fonts, text input/composition, clipboard gestures, focus, and
resource transfer at the same scale as the native test.

COSMIC's Linux services, compositor, and applets do not become browser-compatible
because some toolkit code uses Rust. Identify what was reused, replaced, or
left on Linux. A purpose-built shell using the same theme is distinct from a
port of the existing compositor; use the correct description.

## 5. Compare the boundaries with the same workload

Use the recorded GPU/video path as context, then collect a matched baseline on
the current machines. Do not call old ARM/CPU and x86/GPU samples a controlled
comparison. Keep physical resolution, logical scale, workload, and observation
window fixed where possible.

Start at 3024×1986 physical pixels, 200% scale if the client can present that
size. Also record the Mac display's native size, backing scale, and refresh rate.
Include smaller sizes as a separate test, not a hidden performance improvement.

| Workload | Why it matters |
| --- | --- |
| Type and select source text | Input response, caret, text sharpness, IME |
| Scroll a long file and terminal output | Resource updates and continuous motion |
| Move overlapping windows | Local shell responsiveness and composition |
| Resize a window repeatedly | Coordinate conversion and synchronization |
| Open menus/popups and switch focus | Surface ownership and input routing |
| Browser page and embedded video | Compatibility limits and fallback cost |
| Disconnect/reconnect | Session and resource recovery |

Collect these separately:

- Application changes/draws, encoded frames if present, and client-presented frames.
- Bytes sent in each direction, including startup and resource-cache warmup.
- Server CPU, RAM, GPU rendering and encoding usage; client CPU/GPU and memory.
- Measured input-to-visible-response latency with sample count and p50/p95 where
  enough samples exist. Ping RTT is an additional measurement, not a substitute.
- Resolution, scale, renderer, encoder/codec or command path, network path,
  software revisions, and test duration.
- Dropped/repeated frames, visual faults, pointer accuracy, and unsupported cases.

Use client-local timing or a documented camera method for latency where possible.
If comparing timestamps across machines, explain clock alignment and error.
Compare local window-drag latency separately from remote application response.

Record new results under `experiments/remote-rendering/results/` once an
experiment exists. Include commands, source revisions, logs, and a result summary.
No new result files or invented measurements are provided by this handoff.

## 6. Expand only after the first boundary is proven

Try an unmodified software-production application, then another rendering family.
Keep supported local drawing paths and pixel/video fallbacks explicit. Measure
glass effects locally only after basic text and windows behave correctly.

If a shared cloud GPU is still part of the design, run the existing container
density suite on a graphics-capable host, and add actual delivered-client tests.
EGL concurrency is not desktop density. Keep single-user latency and multi-user
capacity as separate questions.

The earlier 120/240 FPS ambition remains an unvalidated target. Establish correct
text, input, resizing, and a measured 60 Hz baseline before using it as a claim.
Record a negative result if resource transfer, readbacks, or synchronous calls
make a chosen command path worse than video.

## First session on the other Mac

1. Read the handoff and inspect the indexed code; the standard installer is for
   Ubuntu, not macOS. Do not run it on the Mac to prepare a native client.
2. Inventory this Mac's OS, GPU, display, Rust toolchain, and available browser.
3. Choose a Linux execution environment and identify its graphics devices.
4. Inspect and pin the sender/receiver candidates. Write the route map from step 1.
5. Build the smallest real Linux-app-to-Mac experiment, with its scope stated.
6. Save reproducible commands and observations on this research branch.
