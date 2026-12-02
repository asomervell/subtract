#!/bin/bash
set -euo pipefail
umask 077

if (( $# != 4 )); then
    echo "Usage: sudo bash $0 WORKSPACE LOOPBACK_PORT IMAGE CLIENT_PUBLIC_KEY" >&2
    exit 2
fi
name=$1
port=$2
image=$3
public_key=$4
if [[ ! $name =~ ^[a-z][a-z0-9-]{0,29}$ || $name == *- ||
      ! $port =~ ^2[0-9]{4}$ || ! $public_key =~ ^nodekey:[[:xdigit:]]{64}$ ]]; then
    echo "Use a lowercase workspace name, a port from 20000 to 29999, and a Tailcat node public key." >&2
    exit 2
fi

pilot_dir=$(cd "$(dirname "$0")" && pwd)
state="/etc/subtract/workspaces/$name"
install -d -m 0700 /etc/subtract/workspaces
exec 9>/etc/subtract/workspaces/.lock
flock 9
expected=$(printf 'WORKSPACE_PORT=%s\nCLIENT_PUBLIC_KEY=%s\n' "$port" "$public_key")
if [[ -f "$state/config" && $(cat "$state/config") != "$expected" ]]; then
    echo 'This workspace already has a different port or authorized key.' >&2
    exit 1
fi
for config in /etc/subtract/workspaces/*/config; do
    if [[ ! -f "$config" || "$config" == "$state/config" ]]; then
        continue
    fi
    if grep -Fxq -e "WORKSPACE_PORT=$port" -e "CLIENT_PUBLIC_KEY=$public_key" "$config"; then
        echo 'That port or key belongs to another workspace.' >&2
        exit 1
    fi
done

manifest=$(mktemp)
trap 'rm -f "$manifest"' EXIT
bash "$pilot_dir/render-workspace.sh" "$name" "$image" >"$manifest"
install -d -m 0700 "$state"
if [[ ! -f "$state/server.private.json" ]]; then
    XDG_CONFIG_HOME="$state" tailcat genkey --fixed-region --key="$state/server.private.json" >/dev/null
fi
if [[ ! -f "$state/config" ]]; then
    printf '%s\n' "$expected" >"$state/config.new"
    mv "$state/config.new" "$state/config"
fi

k3s kubectl apply -f "$manifest"
k3s kubectl --namespace="subtract-$name" rollout status deployment/workspace --timeout=180s
systemctl enable --now "subtract-port-forward@$name.service" "subtract-tailcat@$name.service"

for (( attempt = 0; attempt < 40; attempt++ )); do
    if [[ -s "/run/subtract-tailcat-$name/address" ]] &&
       curl --silent --fail --max-time 2 --output /dev/null "http://127.0.0.1:$port/healthz"; then
        printf 'Workspace %s is ready. Tailcat address is in /run/subtract-tailcat-%s/address.\n' "$name" "$name"
        exit 0
    fi
    sleep 1
done
echo 'Workspace forwarding did not become ready. Check the systemd units.' >&2
exit 1
