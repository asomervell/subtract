#!/usr/bin/env bash
set -euo pipefail
if [[ "$#" -lt 3 || "$#" -gt 4 ]]; then
  echo 'Usage: prepare-context.sh arm64|amd64 WAYVNC_DEB OUTPUT_DIR [POP_KEYRING]' >&2
  exit 2
fi
arch="$1"; runtime="$2"; output="$3"
keyring="${4:-/usr/share/keyrings/pop-os-archive.gpg}"
[[ "$arch" == arm64 || "$arch" == amd64 ]] || exit 2
[[ ! -e "$output" ]] || { echo 'Output directory already exists.' >&2; exit 2; }
[[ "$(dpkg-deb -f "$runtime" Architecture)" == "$arch" ]] || { echo 'Runtime architecture mismatch.' >&2; exit 2; }
[[ "$(dpkg-deb -f "$runtime" Version)" == 0.10.2-3 ]] || { echo 'GPU experiment requires runtime 0.10.2-3.' >&2; exit 2; }
fingerprint=$(gpg --show-keys --with-colons "$keyring" 2>/dev/null | awk -F: '$1=="fpr" {print $10; exit}')
[[ "$fingerprint" == 63C46DF0140D738961429F4E204DD8AEC33A7AFF ]] || { echo 'Unexpected System76 signing key.' >&2; exit 2; }
experiment=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$experiment/../.." && pwd)
mkdir -p "$output/remote"
cp "$experiment/"{Dockerfile,entrypoint.sh,probe_egl.py,managed-probe.py} "$output/"
cp "$root/remote/"*.sh "$root/remote/"*.py "$output/remote/"
cp "$root/bin/subtract-remote" "$output/subtract-remote"
cp "$root/scripts/benchmark_remote_render.py" "$output/"
cp "$runtime" "$output/wayvnc.deb"
cp "$keyring" "$output/pop-os-archive.gpg"
echo "Prepared $arch context: $output"
