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
if [[ ! $name =~ ^member-[0-9a-f]{32}$ || ! $port =~ ^2[0-9]{4}$ ||
      ! $public_key =~ ^nodekey:[0-9a-f]{64}$ || ! $image =~ ^[a-zA-Z0-9./:_-]+@sha256:[0-9a-f]{64}$ ]]; then
    echo 'Use a generated member workspace name, a port from 20000 to 29999, an image digest, and a Tailcat node public key.' >&2
    exit 2
fi

pilot_dir=$(cd "$(dirname "$0")" && pwd)
namespace="subtract-$name"
state_root=/etc/subtract/workspaces
state="$state_root/$name"
install -d -m 0700 "$state_root"
exec 9>"$state_root/.lock"
flock 9

abort() {
    printf '%s\n' "$1" >&2
    exit 1
}

resource_identity() {
    k3s kubectl get "$@" --ignore-not-found \
        -o 'jsonpath={.metadata.uid}{" "}{.metadata.annotations.subtractos\.com/workspace-claim}{" "}{.metadata.deletionTimestamp}'
}

expected=$(printf 'WORKSPACE_PORT=%s\nCLIENT_PUBLIC_KEY=%s\nWORKSPACE_IMAGE=%s\n' "$port" "$public_key" "$image")
for config in "$state_root"/*/config; do
    if [[ ! -f "$config" || "$config" == "$state/config" ]]; then
        continue
    fi
    if grep -Fxq -e "WORKSPACE_PORT=$port" -e "CLIENT_PUBLIC_KEY=$public_key" "$config"; then
        abort 'That port or key belongs to another workspace.'
    fi
done

scratch=$(mktemp -d "$state_root/.provision.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
bash "$pilot_dir/render-workspace.sh" "$name" "$image" >"$scratch/workspace.yaml"
if [[ -e "$state" || -L "$state" ]]; then
    if [[ ! -d "$state" || -L "$state" || ! -f "$state/claim" || ! -f "$state/config" ||
          $(cat "$state/config") != "$expected" ]]; then
        abort 'Workspace state already exists without a matching provisioning claim.'
    fi
    claim=$(cat "$state/claim")
    [[ $claim =~ ^[0-9a-f]{64}$ ]] || abort 'Workspace claim is invalid.'
else
    identity=$(resource_identity namespace "$namespace")
    [[ -z "$identity" ]] || abort 'The workspace namespace already exists.'
    claim=$(openssl rand -hex 32)
    mkdir -m 0700 "$scratch/state"
    printf '%s\n' "$claim" >"$scratch/state/claim"
    printf '%s\n' "$expected" >"$scratch/state/config"
    mv -T "$scratch/state" "$state"
fi

ensure_owned() {
    local kind=$1 resource=$2 identity uid owner deleting pin
    shift 2
    pin="$state/$kind.uid"
    identity=$(resource_identity "$kind" "$resource" "$@")
    if [[ -z "$identity" && ! -e "$pin" ]]; then
        k3s kubectl create -f -
        identity=$(resource_identity "$kind" "$resource" "$@")
    fi
    read -r uid owner deleting <<<"$identity"
    if [[ -z "$uid" || "$owner" != "$claim" || -n "$deleting" ]]; then
        abort "Workspace $kind is missing or belongs to another provisioning claim."
    fi
    if [[ -e "$pin" ]]; then
        [[ $(cat "$pin") == "$uid" ]] || abort "Workspace $kind was replaced."
    else
        printf '%s\n' "$uid" >"$scratch/uid"
        mv -T "$scratch/uid" "$pin"
    fi
}

ensure_owned namespace "$namespace" <<EOF
apiVersion: v1
kind: Namespace
metadata:
  name: $namespace
  annotations:
    subtractos.com/workspace-claim: "$claim"
EOF

storage_class="subtract-storage-${claim:0:32}"
volume_claims=$(k3s kubectl get pv -o "jsonpath={range .items[?(@.spec.storageClassName=='$storage_class')]}{.metadata.name}{' '}{.spec.claimRef.uid}{'\\n'}{end}")
if [[ -n "$volume_claims" ]]; then
    [[ -f "$state/persistentvolumeclaim.uid" ]] || abort 'Storage class already has a volume.'
    while read -r volume bound_uid; do
        if [[ -n "$volume" && "$bound_uid" != "$(cat "$state/persistentvolumeclaim.uid")" ]]; then
            abort 'Storage class already has a volume for another claim.'
        fi
    done <<<"$volume_claims"
fi

ensure_owned storageclass "$storage_class" <<EOF
apiVersion: storage.k8s.io/v1
kind: StorageClass
metadata:
  name: $storage_class
  annotations:
    subtractos.com/workspace-claim: "$claim"
provisioner: rancher.io/local-path
reclaimPolicy: Delete
volumeBindingMode: WaitForFirstConsumer
EOF

ensure_owned persistentvolumeclaim workspace --namespace="$namespace" <<EOF
apiVersion: v1
kind: PersistentVolumeClaim
metadata:
  name: workspace
  namespace: $namespace
  annotations:
    subtractos.com/workspace-claim: "$claim"
spec:
  accessModes: [ReadWriteOnce]
  storageClassName: $storage_class
  resources:
    requests:
      storage: 10Gi
EOF

if [[ ! -f "$state/server.private.json" ]]; then
    XDG_CONFIG_HOME="$scratch" tailcat genkey --fixed-region --key="$scratch/server.private.json" >/dev/null
    mv -T "$scratch/server.private.json" "$state/server.private.json"
fi

k3s kubectl apply -f "$scratch/workspace.yaml"
k3s kubectl --namespace="$namespace" rollout status deployment/workspace --timeout=180s

pvc_uid=$(cat "$state/persistentvolumeclaim.uid")
binding=$(k3s kubectl get pvc workspace --namespace="$namespace" \
    -o 'jsonpath={.metadata.uid}{" "}{.spec.storageClassName}{" "}{.spec.volumeName}{" "}{.status.phase}')
read -r bound_uid bound_class volume phase <<<"$binding"
if [[ "$bound_uid" != "$pvc_uid" || "$bound_class" != "$storage_class" || -z "$volume" || "$phase" != Bound ]]; then
    abort 'The workspace does not have its expected volume claim.'
fi
binding=$(k3s kubectl get pv "$volume" \
    -o 'jsonpath={.spec.claimRef.namespace}{" "}{.spec.claimRef.name}{" "}{.spec.claimRef.uid}{" "}{.spec.storageClassName}')
[[ "$binding" == "$namespace workspace $pvc_uid $storage_class" ]] || abort 'The bound volume belongs to another claim.'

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
