# Evidence and existing code

## December 1, 2026 client measurements

Both comparisons used the same Apple M5 Max, Chrome 156, and an ARM64 Linux
container over loopback. Timing started at the user's input event and ended
at the first browser frame with the matching changed pixels. It excludes
physical display scanout. The cloud GPU baseline below measured delivered
frames per second, so a latency comparison with GPU video still needs a
matched input-to-display test.

### Grok Bot in the browser

The same official Grok Bot welcome screen ran through Wland and through the
Smithay browser client using full PNGs. The test measured changes to the
Sign-in button on hover and the Terms context menu at 1×. Wland included
app shadow pixels in a 1072×762 buffer, and Smithay used the 1040×760 app crop.
Thirty samples per action and path alternated between the two configurations.
A second 20-sample pass recorded the median WebSocket message payload bytes
from input to the response, including incidental session traffic.

| Action | Wland p50 / p95 | Smithay PNG p50 / p95 | Wland / Smithay payload |
| --- | ---: | ---: | ---: |
| Sign-in hover | 33.3 / 50.0 ms | 49.7 / 51.2 ms | 19.4 / 137.5 KB |
| Terms menu | 42.2 / 43.4 ms | 41.2 / 42.7 ms | 19.9 / 86.0 KB |

Hover timing repeated in the second pass. Menu timing still varied, with
Smithay at 25.1 / 56.5 ms and Wland at 42.5 / 43.3 ms. The result supports a
bandwidth advantage over the full-PNG browser path. The native Mac client's
binary tile updates are a separate transport. A direct Personal M5 Tailnet
ICMP run of 60 samples measured 19.3 ms median and 99.0 ms p95 RTT. This
measures the network only.

### Editor drawing commands

The same file-backed Editor, document and input sequence used full PNGs or
drawing commands. Both Linux runs produced both representations. Chrome used
a 760×480 logical window at device pixel ratio 2. The PNG backing was
760×480 and the command canvas was 1520×960. Timing used compositor screenshots,
with 40 measured samples per action and path on loopback and 32 under pacing.
The controlled relay added 40 ms RTT and paced downstream data at 5 Mbps.
The blocks used an ABBA order in each run.

| Network and action | Full PNG p50 / p95 | Commands p50 / p95 |
| --- | ---: | ---: |
| Loopback typing | 13.3 / 25.4 ms | 13.5 / 22.5 ms |
| Loopback scrolling | 35.4 / 50.4 ms | 35.4 / 50.5 ms |
| Paced link typing | 112.9 / 132.9 ms | 60.5 / 70.9 ms |
| Paced link scrolling | 127.6 / 143.0 ms | 59.9 / 77.5 ms |

Median Editor payload fell from 35.4 KB to 2.7 KB for both actions. The
reduction did little for typical local response and helped on the controlled
link. Those gains apply to an app that emits drawing commands. Grok Bot
continues to send pixel updates. The Mac and browser can move local windows
and update their docks independently of remote application paints.

## November 29, 2026 cloud baseline

The checked-in JSON files record the earlier cloud tests.

## Complete desktop comparison

| Configuration | Physical pixels / scale | Client video FPS | Application drawing | Evidence |
| --- | --- | --- | --- | --- |
| EC2 ARM, 4 vCPU, software drawing + x264 | 3024×1986 / 2× | 15.8 | About 8–9 FPS while streaming | [CPU results](../../experiments/gpu-sandbox/results/2026-11-29-ec2-cpu-desktop.json) |
| EC2 ARM, 8 vCPU, software drawing + x264 | 3024×1986 / 2× | 22.27 | About 11.7–12.3 FPS | Same CPU record |
| EC2 ARM, 8 vCPU, eight encoder threads | 3024×1986 / 2× | 21.82 | Not separately recorded in this row | Same CPU record; extra threads did not materially help |
| EC2 ARM, 8 vCPU, software drawing + x264 | 1920×1200 / 1× | 25.81 video / 24.34 client render | About 25.1–25.3 FPS | Same CPU record |
| GCP x86, 4 vCPU, T4 drawing + NVENC | 3024×1986 / 2× | About 60 | About 60 FPS | [GPU desktop results](../../experiments/gpu-sandbox/results/2026-11-29-gcp-desktop.json) |

Both complete-desktop configurations used COSMIC nested in a headless Sway host
with native Wayland and Xwayland disabled. Their application processes and
rendering were remote. Moonlight on the Mac used VideoToolbox decoding and Metal
presentation; that is not the proposed graphics-command renderer.

This was a practical comparison, not a controlled hardware benchmark: architecture,
Sunshine version, capture path, encoder, and network path differed. The CPU path
used shared-memory capture and direct UDP at about 6 ms RTT. The GPU path used
Sunshine/NVENC over Tailscale UDP at about 24 ms RTT. The recorded codec is H.264.
The conversation mentioned HEVC, but no HEVC comparison is established here.

Client video can repeat unchanged application content. Application draw callbacks,
video FPS, client presentation FPS, and input-to-display latency are separate
measurements. No instrumented input-to-display latency was recorded.

## Blur regression

The [GPU record](../../experiments/gpu-sandbox/results/2026-11-29-gcp-desktop.json)
contains the changing-window test and controls:

- Before the fix: 95 missing-window frames out of 829 host captures.
- Fresh session with blur: 25 missing-window frames in 240 sampled client frames.
- Fresh session without blur: zero in 240 sampled client frames.
- Final blur-disabled profile: zero missing windows or broken grids in 1,440
  sampled Mac screenshots over about 62 seconds.

Sampling was about 23 Hz, not every 60 Hz delivered video frame. This supports
the workaround for the observed workload, not indefinite stability. Transparency
was retained. The experimental EGL wrapper was removed. Moving glass to a local
renderer remains untested.

## Earlier plumbing and component tests

Two software-rendered container desktops were checked for separate credentials,
homes and process namespaces, native keyboard/pointer delivery, and independent
restart behavior. That was basic separation testing, not a container-escape audit.

The [T4 component record](../../experiments/gpu-sandbox/results/2026-11-29-t4.json)
includes about 190 FPS for an offscreen shader with CPU readback and about 245 FPS
for solid-color NVENC. Two, four, and eight EGL processes shared the T4. The
SageMaker environment exposed no DRM render nodes, so a full COSMIC desktop did
not start there. These numbers establish component capability, not client speed
or desktop density.

Early VNC checks reported about 13–14 FPS capture for the nested software desktop
and the configured 30 FPS cap for a simpler Wayland scene at the same size.
Those are conversation-reported capture observations, not delivered-client
benchmarks stored in the three result files. They did not prove an inherent VNC
ceiling. The nested host, renderer, frame pacing, capture, and encoding all matter.

## Code you can inspect now

| Path | Purpose and limit |
| --- | --- |
| [`bin/subtract-remote`](../../bin/subtract-remote) | Linux remote setup, renderer selection, lifecycle, size/scale |
| [`remote/`](../../remote/) | Headless Sway/COSMIC startup, theme, scale, and environment helpers |
| [`scripts/prepare_gpu_host.sh`](../../scripts/prepare_gpu_host.sh) | Linux NVIDIA host preparation; inspect before running on a target |
| [`scripts/build_wayvnc_deb.sh`](../../scripts/build_wayvnc_deb.sh) | Private WayVNC/NeatVNC/AML runtime build |
| [`patches/neatvnc-async-resize.patch`](../../patches/neatvnc-async-resize.patch) | Resize acknowledgement changes |
| [`scripts/benchmark_remote_render.py`](../../scripts/benchmark_remote_render.py) | Native GTK GL workload and changing-window stress; counts drawing callbacks |
| [`experiments/gpu-sandbox/`](../../experiments/gpu-sandbox/) | Container context, Dockerfile, entrypoint, probes, and suite |
| [`experiments/gpu-sandbox/run-gpu-suite.py`](../../experiments/gpu-sandbox/run-gpu-suite.py) | Proposed full-session 1/2/4/8 density measurements; GPU-required runs remain unvalidated |
| [`settings/`](../../settings/) | Existing Rust/libcosmic application; a candidate to inspect for a toolkit experiment, not a Mac-ready frontend |
| [`docs/remote-desktop.md`](../remote-desktop.md) | Linux setup and acceptance details |

The container files implement VNC. They do not automatically reproduce the
Sunshine/Moonlight test setup. Host GPU success does not mean the container
density suite has passed. No Mac frontend, graphics interception driver, or
display-list sender exists in these paths.

## Relevant history

| Commit | Work |
| --- | --- |
| `6872c09` | Explicit GPU profile and full-resolution benchmark |
| `cac8696` | NVIDIA driver handling in the GPU test profile |
| `d81d8e5` | Container separation and shared graphics component probes |
| `9b80756` | GPU-required sandbox density suite |
| `2572d86` | NVIDIA graphics and encoding libraries |
| `eeddfdd` | Blur workaround and full GPU desktop evidence |
| `f1f8a09` | CPU-only desktop/video comparison |

These commits are ancestors of this branch. Use `git show COMMIT` to inspect them.

## Hosting constraints discussed

AWS ordinary CPU instances did not supply a graphics device for our desktop.
The earlier chat considered fractional G6f, shared GPU containers, vGPU, managed
GPU sandboxes, WorkSpaces, and EC2 Mac. G6f launching was quota-blocked; a managed
compute GPU was not enough without graphics-device access. WorkSpaces was not
established as a drop-in host for this custom desktop. No alternative provider
or instance family removes the need to verify rendering, capture, and encoding.

On November 30, this chat checked EC2 quota-request history across 17 enabled
regions. Only Northern California and Oregon had matching requests: both asked
for 4 G/VT vCPUs, both showed `CASE_OPENED`, and both effective quotas were zero.
Support-case messages were unavailable through the API on the account's support
plan. Do not treat old prices, quotas, host addresses, or shutdown timers as current.

The original conversation mentioned Downloads reports and screenshots. They
were not found in the current Downloads inventory, so this branch does not claim
to contain those raw captures. It carries the existing structured results,
source, provenance, and research notes; credentials and connection addresses
are not needed for the handoff.
