# Remote rendering: start here

Prepared November 30, 2026. Branch: `codex/remote-rendering-research`.
Based on `main` at `d08843e`. This branch captures research and existing experiments;
it does not yet implement graphics-command remoting or a WASM desktop client.

## What we want to build

Run application processes and keep files on a remote Ubuntu machine. Use the
Mac's GPU for as much of the desktop experience as practical: windows, movement,
composition, text, effects, and eventually application drawing. Explore a native
Rust client and a browser client using Rust/WASM/WebGPU.

Keep a GPU-backed remote desktop with video streaming as a measured baseline.
Compare it with splitting the work earlier in the rendering pipeline. A per-window
video client, a graphics-command client, and a UI/display-list client move different
amounts of work to the Mac; they must be measured separately.

The product is a beautiful, clean desktop for software producers. The useful
workload is an editor, terminal, browser, text selection, scrolling, window
movement, and resizing at Retina resolution. COSMIC is an implementation we can
study and adapt, not a reason to make users understand desktop internals.

## Read in this order

1. [The split points and candidate architectures](docs/remote-rendering/architecture.md).
2. [What was tested and what the results establish](docs/remote-rendering/evidence.md).
3. [The next investigation and build experiments](docs/remote-rendering/build-plan.md).
4. [The original questions and decisions](docs/remote-rendering/conversation.md).

The implementation and results already in this branch are indexed in the evidence
document. No access to the original chat or the first Mac is needed to read them.
The new client/server split still needs investigation and implementation.

## Get this branch on another Mac

For a new checkout:

```sh
git clone --branch codex/remote-rendering-research https://github.com/asomervell/subtract.git
cd subtract
```

For an existing checkout, with local work saved:

```sh
git fetch origin
git switch --track origin/codex/remote-rendering-research
```

If the local branch already exists, switch to it and use `git pull --ff-only`.
Open this repository in your coding agent and give it the prompt below.

## Prompt for the next agent

> Read REMOTE_RENDERING_HANDOFF.md and all four linked research documents.
> Review the existing Linux remote-desktop code and benchmark results before
> proposing changes. Investigate how to keep application processes on Ubuntu
> while moving window management, composition, and useful application rendering
> onto this Mac's GPU. Compare the exact boundaries: full-desktop video,
> per-window buffers/video, graphics API commands, and toolkit display lists.
> Establish the smallest viable path for a native Rust/Metal client and assess
> whether a browser WASM/WebGPU client can share it. Inspect and pin actual
> upstream code; identify the Linux server integration, Mac rendering backend,
> and application compatibility limits. Then build the smallest end-to-end
> experiment that resolves the main uncertainty, using a real text application
> with typing, scrolling, and resizing. Keep the cloud GPU/video baseline for
> comparison. Report what rendered where, bytes transferred, server CPU/GPU,
> client GPU, and measured latency. Treat the proposed experiments and performance
> targets as proposals, not completed work. Do not substitute a local animation
> or an FPS counter for remote application behavior.

## What we know now

- A complete T4-backed cloud desktop reached about 60 application draw FPS and
  60 client video FPS at 3024×1986, 200% scale, using H.264 NVENC and Moonlight.
- CPU-rendered/CPU-encoded EC2 at that size delivered about 16–22 video FPS in
  the changing-grid workload. Removing blur did not close the gap.
- Disabling COSMIC glass blur eliminated the observed disappearing-window
  failure in a short test; translucency remained. Local glass is a new experiment.
- The Mac-GPU architecture was discussed, not built. Wayland carries application
  buffers; forwarding it does not automatically move application drawing to the Mac.
- The observed CPU-host RTT was about 6 ms; the GCP GPU path was about 24 ms.
  Neither is a measured input-to-display latency or a promise for another Mac.

## Environment and scope

The current repository contains the Subtract installer, Linux session code,
container experiment, and result JSON files. It has no native Mac client, browser
renderer, remote graphics driver, scene protocol, or scripted Sunshine/Moonlight
deployment. The recorded GPU stream was configured during the original session.

AWS checks on November 30 found both G/VT quota requests still `CASE_OPENED`,
with zero effective vCPUs in Northern California and Oregon. These are historical
observations; recheck when choosing a host. Existing hosts and shutdown schedules
from the original chat are not assumed to be available.

Prototype with a local Linux VM or an available Linux host if useful; record
where rendering actually occurs. Cloud provisioning is separate from this
documentation handoff. The original [`STATE.md`](STATE.md) predates this work.

Keep original Subtract code under Apache-2.0 and preserve upstream licenses.
COSMIC compositor derivatives involve GPL-3.0-only code; libcosmic modifications
involve MPL-2.0. See [third-party notices](THIRD_PARTY_NOTICES.md) before choosing
what code to reuse or port.
