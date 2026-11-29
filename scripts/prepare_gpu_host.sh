#!/usr/bin/env bash
# Prepare a dedicated Ubuntu NVIDIA test host; does not launch/stop EC2 instances.
set -euo pipefail
[[ "$EUID" -eq 0 ]] || { echo 'Run with sudo on the GPU test host.' >&2; exit 2; }
source /etc/os-release
[[ "$ID" == ubuntu ]] || { echo 'This driver bootstrap requires Ubuntu.' >&2; exit 2; }
found=0
for vendor in /sys/bus/pci/devices/*/vendor; do
  [[ -r "$vendor" ]] || continue
  [[ "$(cat "$vendor")" == 0x10de ]] && found=1
done
[[ "$found" -eq 1 ]] || { echo 'No NVIDIA PCI device found; refusing a CPU-only test host.' >&2; exit 1; }
export DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=a
apt-get update -qq
apt-get install -y --no-install-recommends ubuntu-drivers-common "linux-headers-$(uname -r)" mesa-utils ffmpeg python3-gi gir1.2-gtk-3.0
# Let Ubuntu resolve the supported server driver instead of pinning an obsolete branch.
ubuntu-drivers install --gpgpu
# --gpgpu installs a headless compute stack. Add the matching EGL/GBM graphics,
# NVENC/NVDEC libraries and nvidia-smi required by a remote desktop.
branch=$(dpkg-query -W -f='${Package} ${db:Status-Status}\n' 'nvidia-headless-*' 2>/dev/null \
  | sed -nE 's/^nvidia-headless-(no-dkms-)?([0-9]+(-server)?)(-open)? installed$/\2/p' \
  | sort -Vu | tail -n 1)
[[ -n "$branch" ]] || { echo 'Cannot identify the installed NVIDIA driver branch.' >&2; exit 1; }
apt-get install -y --no-install-recommends \
  "nvidia-utils-$branch" "libnvidia-gl-$branch" "libnvidia-extra-$branch" \
  "libnvidia-encode-$branch" "libnvidia-decode-$branch" \
  libnvidia-egl-wayland1
printf '%s\n' 'nvidia_drm' > /etc/modules-load.d/subtract-gpu.conf
printf '%s\n' 'options nvidia_drm modeset=1' > /etc/modprobe.d/subtract-gpu.conf
usermod -aG video,render ubuntu
echo 'Driver installed. Reboot the test host, then verify nvidia-smi and /dev/dri/renderD*.'
echo 'Run as ubuntu: subtract-remote setup --renderer gpu --scale 2 --geometry 3024x1986 --fps 60'
echo 'GPU rendering and NVENC must be measured before claiming an accelerated desktop.'
