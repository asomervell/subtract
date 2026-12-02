# Computer controller

The controller holds a PostgreSQL advisory lock and reconciles the desired state in `computers`. Kubernetes objects and observed updates are tied to the Computer UUID, account UUID, and current revision. The controller records status in PostgreSQL after confirming that Kubernetes is running the intended pod.

Each Computer gets a private Service and a fresh encrypted 40 GiB gp3 claim in its account namespace. Desktop files, app profiles, and Docker data live on that claim. The workspace and its Docker daemon share a Nitro guest kernel. The daemon listens on a local Unix socket. The trusted Tailcat gateway runs on the platform pool and can forward only to its assigned Computer. The workspace has no AWS or Kubernetes credentials. The Nitro Cedar policy disables the guest-local EC2 metadata endpoint.

Small reserves 1 vCPU and 2 GiB. Large reserves 4 vCPU and 16 GiB. Admission uses each compatible node's current allocatable capacity, real pod requests, and Nitro overhead, and keeps 20% CPU and memory headroom. Resize keeps the current pod running while waiting for room. A failed recreation attempts to restore the previous size on the same disk. The infrastructure layer supplies warm nodes. The controller queues requests when there is insufficient capacity in the disk's availability zone.

## Build and configuration

Build `Dockerfile` for `linux/arm64` with `GATEWAY_IMAGE` set to the pinned Linux ARM64 gateway image. Render `CONTROLLER_IMAGE` in `kubernetes.yaml` to the immutable controller image reference. The bootstrap manifest expects the account's dedicated EKS cluster and the platform and sandbox pools.

Set these keys on the `subtract-platform/subtract-controller-config` ConfigMap.

- `WORKSPACE_IMAGE` is the COSMIC native image's SHA-256 reference.
- `GATEWAY_IMAGE` is the Tailcat gateway's SHA-256 reference.
- `SUBTRACT_RELAY_HOST` and `SUBTRACT_RELAY_IPV4` identify the private-access relay.
- `PRIVATE_CIDRS` lists additional protected IPv4 CIDRs as comma-separated entries.

Put the scoped controller connection URL in the `DATABASE_URL` key on `subtract-platform/subtract-controller-connection`. Use PostgreSQL `sslmode=verify-full` and the baked CA at `/etc/subtract-poc/rds-ca.pem`.

Run the mock lifecycle suite from this directory with:

```sh
PYTHONDONTWRITEBYTECODE=1 uv run --python 3.13 --with-requirements requirements.txt \
  python -m unittest discover -s tests -v
```
