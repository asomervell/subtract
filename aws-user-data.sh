#!/bin/bash
# EC2 Ubuntu 26.04/24.04 (including Minimal): run by cloud-init as root.
# Pass via aws-minimal.sh or paste into Advanced details > User data at launch.
# Requires the remote-enabled Subtract release (v0.4.2 or newer) to be published.
# Select your SSH key pair and allow TCP 22 from your IP in the security group.
# VNC stays on loopback; do not add a public TCP 5901 rule.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive

getent passwd ubuntu >/dev/null || {
    echo 'This example requires an Ubuntu AMI with the default ubuntu account.' >&2
    exit 1
}

# Use Canonical's ARM64 mirror on ARM; on AMD64 keep all suites on EC2's
# regional mirror. Suite names and archive signature checks remain unchanged.
sources=/etc/apt/sources.list.d/ubuntu.sources
if [[ -f "$sources" ]]; then
    if [[ "$(dpkg --print-architecture)" == arm64 ]]; then
        sed -i -E 's|^URIs: https?://([a-z0-9-]+\.ec2\.archive\.ubuntu\.com/ubuntu\|security\.ubuntu\.com/ubuntu\|ports\.ubuntu\.com/ubuntu-ports)/?$|URIs: https://ports.ubuntu.com/ubuntu-ports|' "$sources"
    else
        regional_mirror="$(sed -nE 's|^URIs: (https?://[a-z0-9-]+\.ec2\.archive\.ubuntu\.com/ubuntu)/?$|\1|p' "$sources" | head -n 1)"
        if [[ -n "$regional_mirror" ]]; then
            sed -i -E "s|^URIs: https?://security\.ubuntu\.com/ubuntu/?$|URIs: $regional_mirror|" "$sources"
        fi
    fi
fi

apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=30 update -qq
apt-get -o DPkg::Lock::Timeout=300 install -y --no-install-recommends ca-certificates curl sudo
install -d -m 0755 /opt/subtract-bootstrap
curl --fail --location --retry 5 --retry-delay 5 \
    https://subtractos.com/install.sh \
    -o /opt/subtract-bootstrap/install.sh
chmod 0644 /opt/subtract-bootstrap/install.sh

# cloud-init runs as root; the desktop installer must run as its owning user.
runuser -l ubuntu -c \
    'bash /opt/subtract-bootstrap/install.sh --remote --scale=1 --geometry=1920x1200 --fps=30'

# Written only after installation and remote-service readiness checks succeed.
touch /var/lib/subtract-bootstrap.complete
echo 'Subtract bootstrap complete. VNC credentials: /home/ubuntu/.config/subtract/remote/credentials.txt'
