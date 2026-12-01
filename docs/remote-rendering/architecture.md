# Where to split the desktop

These are research options, not an implemented architecture. The comparison
captures the November 29 discussion, with primary references checked November 30.

## The two ends of the design

The working GPU/video baseline:

```text
Ubuntu: applications → render windows → compose desktop → encode video
Mac:    receive video → hardware decode → display
Input:  Mac → Ubuntu application/session
```

The proposed local rendering path:

```text
Ubuntu: application processes, files, services → state / drawing / resources
Mac:    receive updates → draw windows and contents → compose → display
Input:  local shell handles movement; application actions return to Ubuntu
```

Both are interactive. Video transport does not prevent typing, clicking, or
dragging. The difference is which work crosses the network and where it executes.

## Candidate boundaries

| Boundary | Network payload | Remote work | Mac work | Current evidence |
| --- | --- | --- | --- | --- |
| Full-desktop VNC | Encoded pixel updates | Applications, window drawing, composition, capture | Decode and display; send input | Implemented baseline; early nested software path was slow |
| Full-desktop video | H.264 video in the recorded tests | Applications, rendering, composition, video encoding | Hardware decode and display; send input | One T4 desktop observed near 60 FPS |
| Per-window buffers or video | Window metadata and changed pixels or encoded surfaces | Applications and window-content rendering; optional surface encoding | Compose windows; potentially handle moves/effects locally | Discussed; not built here |
| Graphics API commands | Graphics operations, resources, synchronization | Applications and command generation | Execute supported drawing commands and compose | Discussed; Linux-to-Mac route unproven |
| Toolkit scene/display lists | Text, shapes, images, clips, transforms, resources | Application logic and supported toolkit state | Render supported UI and compose | Discussed; requires a sender/backend integration |
| Application-level state | Documents, UI models, actions | Domain logic and storage | A locally implemented UI | Alternative to evaluate; substantial UI work and not transparent to arbitrary applications |

A hybrid can use command/display-list rendering for supported families and pixels
or video for others. Compatibility must be described per application and rendering
path. A local shell with remote video windows is a useful intermediate result;
it does not eliminate remote application rendering or encoding.

## Why Wayland is a boundary, not the whole solution

The [Wayland architecture](https://wayland.freedesktop.org/architecture.html)
describes applications drawing into buffers that the compositor combines.
It does not give the compositor a universal toolkit-level description of text
and widgets. Sending those buffers to the Mac moves composition, while the
application still draws its contents remotely.

Moving that drawing requires interception earlier: a graphics API, a toolkit
renderer, or an application-specific model. Linux shared-memory and DMA-BUF
handles also cannot simply be used as local Mac/browser resources. A transport
must define resource creation, ownership, updates, and lifetime.

## Rust, COSMIC, and the Mac GPU

The [pinned libcosmic manifest](https://github.com/pop-os/libcosmic/blob/009fb9d4138f25615122c4ccc42d025472da9cdd/Cargo.toml)
exposes an Iced/wgpu renderer. [wgpu](https://wgpu.rs/) supports native Metal and
browser WASM backends using WebGPU or WebGL2. This is a reason to investigate
shared rendering code, not evidence that a complete desktop can already compile
to WASM.

The [COSMIC compositor manifest](https://github.com/pop-os/cosmic-comp/blob/master/Cargo.toml)
includes Linux session, display, input, and graphics dependencies. A browser port
needs replacements for those interfaces. The compositor's Linux renderer and
libcosmic's toolkit renderer are different integration surfaces; do not treat
`wgpu` support in libcosmic as a portable backend for all of cosmic-comp.

Native Rust/wgpu is a useful first Mac receiver because it can use Metal. A
browser version could share protocol and rendering code where supported, but
needs separate investigation of presentation, input, resource transfer, and
browser capabilities. A native receiver succeeding does not prove the WASM build.

## Projects discussed

| Project | What it contributes | What we still need to establish |
| --- | --- | --- |
| [Gfxstream](https://github.com/google/gfxstream) | Its README describes graphics API streaming, including network sockets | A usable Linux application sender, Mac graphics backend, transport, and presentation path for this workload |
| [Greenfield](https://greenfield.app/pages/design/) | Browser Wayland composition; its documented remote path encodes application surfaces to video | Whether useful pieces fit our shell; it is not proof of local application drawing or a CPU-only server |
| [Waypipe](https://gitlab.freedesktop.org/mstoeckl/waypipe) | Candidate to inspect for Wayland forwarding and resource handling | Mac/browser endpoint and rendering boundary; its upstream README was not retrievable during this handoff |
| [libcosmic](https://github.com/pop-os/libcosmic) / [Iced](https://github.com/iced-rs/iced) | Candidate toolkit integration for UI drawing | Exact renderer seam, portability of the chosen revision, and behavior with a real remote process |
| [Sunshine](https://github.com/LizardByte/Sunshine) / [Moonlight](https://github.com/moonlight-stream/moonlight-qt) | The already tested full-video baseline | Reproducible deployment and matched measurements on the new environment |

The first three were research candidates, not installed Mac-GPU integrations.
Greenfield's design document describes per-application video encoding and browser
composition. Its transport discussion is version-specific; inspect current code
before adopting it. Gfxstream's network capability alone does not establish a
general Linux-to-Metal desktop.

## Application compatibility

Investigate a rendering family before writing one adapter per application:

- COSMIC/Iced applications: a toolkit renderer or display-list seam.
- GTK and Qt applications: their actual renderer and GPU/software paths.
- Browser/Electron applications: compositor, GPU process, canvas, and video paths.
- OpenGL/Vulkan applications: command interception and backend compatibility.
- Software-rendered applications: changed pixels until another integration exists.

These are investigation categories, not support commitments. Rich text, IME,
selection, popup surfaces, menus, drag-and-drop, clipboard, fractional scale,
font fallback, and video can each expose a different limitation.

## Protocol and latency questions

The following are proposed design requirements, not an existing wire format:

- Stable session/window/resource IDs, coordinate spaces, scale, and pixel formats.
- Versioned messages and bounded resource sizes and lifetimes.
- A clear owner for focus, window placement, resize acknowledgements, and input.
- Cached fonts, glyph/image resources, textures, and shaders where appropriate.
- Batched asynchronous drawing; avoid a network round trip per graphics call.
- Explicit handling of readbacks, fences, destruction, disconnect, and reconnect.
- Separate measurements for locally handled shell feedback and remote app response.

At 5 ms RTT, four serial network round trips consume 20 ms before other work.
A 60 Hz frame is about 16.7 ms; 120 Hz is 8.3 ms; 240 Hz is 4.2 ms. This arithmetic
does not predict achievable frame rate. Command remoting can lose to video when
synchronization or resource transfers dominate. Measure instead of assuming that
earlier in the pipeline is always faster.
