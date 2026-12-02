# Trusted Tailcat gateway

Run one gateway per Computer in the trusted platform namespace. Set
`SUBTRACT_WORKSPACE_ENDPOINT` to the Computer's private
`member-<32 hex>.acct-<32 hex>.svc.cluster.local:8080` endpoint and
`SUBTRACT_RELAY_HOST` to the configured TLS DERP hostname. The gateway
serves only TCP 8080 inside Tailcat. Kubernetes uses the
`/usr/local/bin/poc-gateway health` exec probe through a container-local
readiness listener.

The provisioner captures the JSON output of
`/usr/local/bin/poc-gateway keygen --region=relay.poc.subtractos.com`.
Store its `server_key` object in the Computer's trusted Kubernetes Secret
as `server.private.json`, and return `address` only through the
authenticated device-pairing flow. The DERP admission service may use the
`public_key` value. The keygen subcommand works offline.

Mount the gateway Secret at `/etc/subtract-gateway` with both
`server.private.json` and `allowlist`. The allowlist contains newline-separated
`nodekey:` device public keys. An empty file denies all devices. Use a Recreate
Deployment and replace the gateway pod on a grant change while retaining its
server key. On SIGTERM the old process closes its workspace and Tailcat
connections. The replacement admits only the new allowlist.
