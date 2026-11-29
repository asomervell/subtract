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

apt-get update -qq
apt-get -o DPkg::Lock::Timeout=300 install -y --no-install-recommends ca-certificates curl sudo
install -d -m 0755 /opt/subtract-bootstrap
curl --fail --location --retry 5 --retry-delay 5 \
    https://subtractos.com/install.sh \
    -o /opt/subtract-bootstrap/install.sh
chmod 0644 /opt/subtract-bootstrap/install.sh

# cloud-init runs as root; the desktop installer must run as its owning user.
runuser -l ubuntu -c \
    'bash /opt/subtract-bootstrap/install.sh --remote --scale=2 --geometry=3024x1850'

# Written only after installation and remote-service readiness checks succeed.
touch /var/lib/subtract-bootstrap.complete
echo 'Subtract bootstrap complete. VNC credentials: /home/ubuntu/.config/subtract/remote/credentials.txt'
