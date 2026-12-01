# COSMIC GPU sandbox experiment

For the broader local-GPU proposal, read the [remote rendering handoff](../../REMOTE_RENDERING_HANDOFF.md).
One full GPU **host** desktop was subsequently tested with Sunshine/Moonlight;
see [the evidence](../../docs/remote-rendering/evidence.md). That does not validate
GPU desktop density or add Sunshine to the container implementation below.

This is a native Wayland/COSMIC container prototype, with a private home, D-Bus,
Wayland sockets, process namespace and generated VNC password per container.
Containers share the host kernel and GPU driver; they are not hardware-isolated
VMs and have no reserved fraction of GPU time. Xwayland is disabled.

It currently provides the VNC desktop baseline. Sunshine/Moonlight streaming is
not installed or validated by these files.

## Build on a Linux host

Obtain the matching `subtract-wayvnc_0.10.2-3_ARCH.deb` from the native build
artifacts of [run 46295658811](https://github.com/asomervell/subtract/actions/runs/46295658811).
The context helper needs Bash, dpkg-deb, GnuPG and a trusted System76 apt keyring;
it checks the runtime version/architecture and primary signing-key fingerprint.

```sh
bash experiments/gpu-sandbox/prepare-context.sh amd64 \
  /path/subtract-wayvnc_0.10.2-3_amd64.deb /tmp/subtract-gpu-context
docker build -t subtract-gpu-sandbox /tmp/subtract-gpu-context
```

Docker resolves the Ubuntu 26.04 base image at build time. Record the resulting
image digest for each experiment. Managed GPU jobs used immutable ECR digests.

## Run

For software plumbing checks:

```sh
docker run -d --name subtract-a --shm-size=1g --memory=2500m --pids-limit=512 \
  -p 127.0.0.1:15901:5901 subtract-gpu-sandbox
```

For a GPU-required session, first install the graphics driver and NVIDIA
Container Toolkit on the host, configure the Docker runtime, then use:

```sh
docker run -d --name subtract-a --shm-size=1g --memory=2500m --pids-limit=512 \
  --gpus all --runtime nvidia --device=/dev/dri/renderD128 \
  -e SUBTRACT_RENDERER=gpu -p 127.0.0.1:15901:5901 subtract-gpu-sandbox
```

Each sandbox defaults to 3024x1986, 200% scaling and a 60 fps VNC cap. That cap is
not a measured delivery rate. Change `SUBTRACT_GEOMETRY`, `SUBTRACT_SCALE` and
`SUBTRACT_FPS` at creation. Authentication uses `ubuntu` and the password in the
container's `/home/ubuntu/.config/subtract/remote/credentials.txt`. Publish only
on loopback and forward the selected host port through SSH.

The dedicated remote sandbox omits the local lock-screen process: COSMIC's locker
locks immediately when logind is unavailable. Access is authenticated through
VNC/SSH. Idle display-off/suspend are disabled. Do not use this profile for a
physical desktop or mount an existing user's home into it.

## What has been checked

On Ubuntu 26.04 ARM64, two complete software-rendered COSMIC sessions started
simultaneously with separate authentication, files and process namespaces. The
VNC framebuffer was 3024x1986. Native Super opened the launcher, typing reached
it, and Super+T launched COSMIC Terminal after that optional package was installed.
Using sandbox A's password against sandbox B was rejected. No X11 process ran.
Typing a command into the native terminal created a marker only in sandbox A;
clicking its close button closed that terminal. Restarting A retained its
password and files while B's desktop kept running.

On an Oregon SageMaker T4 GPU job, EGL rendering and NVENC encoding succeeded.
Separate EGL processes shared the GPU at concurrency 2, 4 and 8. These probes do
not establish complete desktop density. The managed environment had no DRM
render nodes, including in sysfs, so the full GPU COSMIC session could not start.

See `results/2026-11-29-t4.json` for the bounded synthetic measurements. The GL
probe draws a full-frame shader into an offscreen pbuffer. The encode probe uses
a solid-color source, GPU upload and H.264 NVENC; it is a best-case component
test, not real desktop video. Neither measures client display fps or latency.

## Remaining acceptance work

Run GPU-required complete desktop sessions on a host exposing the assigned DRM
device. Verify renderer names, capture/encode behavior, native input, text
quality, client display fps/latency, resizing, and per-session memory at 1/2/4/8
sessions. Measure active and idle cases. GPU-context sharing alone is insufficient
to claim that eight desktops meet a particular frame-rate target.

`run-gpu-suite.py --image IMAGE --dry-run` prints the intended container command.
On a prepared GPU host, run it with Docker access to probe 1/2/4/8 sessions. It
records the actual renderer, physical dimensions, application draw callbacks,
CPU memory and GPU memory. It skips counts that exceed the measured memory
budget, removes its own containers afterwards, and has a 15-minute suite deadline.
Its correctness flag requires hardware drawing at the requested physical size;
it does not mean a client frame-rate or latency target was reached. This complete
GPU-desktop suite still awaits a host exposing a DRM render node.
