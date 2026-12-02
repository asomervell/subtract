# Subtract AWS proof of concept

The POC runs in the dedicated **Subtract POC** AWS Organizations member account in Northern California (`us-west-1`). The member account is the billing boundary. The stack and its Kubernetes-created resources also carry the `Project=subtract-poc` tag. The OpenTofu provider and operator commands check the account before making changes.

```mermaid
flowchart LR
    browser[Mac browser] -->|Google sign-in and device pairing| dashboard[ECS dashboard]
    dashboard -->|Desired state and device grants| db[(Private Aurora PostgreSQL)]
    controller[EKS controller] --> db
    controller --> sandbox
    mac[Native Subtract Mac client] <-->|Tailcat encrypted transport| gateway[Trusted Computer gateway]
    mac <-.->|Regional fallback| relay[Authenticated DERP relay]
    relay <-.-> gateway
    relay -->|Verify node key| db
    gateway <-->|Wayland surface updates and input| sandbox[Computer Nitro Sandbox]
    sandbox --> disk[(Computer-only encrypted EBS)]
```

The Mac renders native windows with Metal. The Smithay Wayland compositor, COSMIC applications, and Docker daemon run inside the Computer. Each account gets a namespace, and each Computer gets its own guest kernel and 40 GiB disk. The Mac receives a device-bound activation after pairing in the dashboard. The gateway is outside the guest. It admits enrolled Mac keys and forwards only to its assigned Computer.

Small reserves 1 vCPU and 2 GiB. Large reserves 4 vCPU and 16 GiB. Changing size restarts the guest and retains its disk. The controller keeps 20% CPU and memory headroom on each sandbox node. The POC permits one sandbox node by default, with an option for two. Stripe Checkout and webhooks use test mode.

## Deploy

Use the `subtract-poc` AWS CLI profile with the dedicated member account role. The commands need OpenTofu, AWS CLI with Session Manager plugin, kubectl, psql, Docker, and Python 3. Keep state and configuration in a private directory. On macOS the default is `~/Library/Application Support/Subtract POC`.

```sh
export SUBTRACT_POC_ACCOUNT_ID='replace-with-dedicated-member-account-id'
export AWS_PROFILE=subtract-poc AWS_REGION=us-west-1
export SUBTRACT_POC_STATE_DIR="$HOME/Library/Application Support/Subtract POC"
export TF_DATA_DIR="$SUBTRACT_POC_STATE_DIR/tofu-data"
mkdir -p -m 700 "$SUBTRACT_POC_STATE_DIR"
infra=experiments/subtract-poc/infra
ops=experiments/subtract-poc/ops/poc.py
state="$SUBTRACT_POC_STATE_DIR/terraform.tfstate"
plan="$SUBTRACT_POC_STATE_DIR/base.tfplan"
tofu -chdir="$infra" init
tofu -chdir="$infra" plan -input=false -state="$state" -out="$plan" \
  -var="expected_account_id=$SUBTRACT_POC_ACCOUNT_ID"
tofu -chdir="$infra" apply -input=false -state="$state" "$plan"
python3 "$ops" configure-database
python3 "$ops" bootstrap-cluster
```

Publish Linux ARM64 images with `python3 "$ops" publish ROLE LOCAL_IMAGE REVISION`. Roles are `dashboard`, `provisioner`, `workspace`, `gateway`, and `derper`. Start with a clean workspace image from the [COSMIC Dockerfile](../wayland-browser/cosmic/Dockerfile). The controller image build takes `--build-arg GATEWAY_IMAGE=<published-gateway-URI-with-digest>`. All deployment arguments use the `sha256:…` portion of the published URI.

```sh
python3 "$ops" deploy-controller "$provisioner_digest" "$workspace_digest" "$gateway_digest"
python3 "$ops" install-relay "$derper_digest"
```

Delegate only `poc.subtractos.com` in the parent zone to the Route 53 nameservers in the `dns_name_servers` output. Run `python3 "$ops" open-relay` after delegation. Verify `https://relay.poc.subtractos.com/derp/probe` before dashboard deployment.

Build the signed Mac distribution with [macos/build.sh](macos/build.sh). The script takes an output directory and requires `SUBTRACT_DEVELOPER_ID` and the `SUBTRACT_NOTARY_PROFILE` already configured on the signing Mac. Put the resulting `Subtract-Team-Pilot.zip` in the dashboard image build context before publishing the release dashboard image. This client uses a distinct macOS Keychain service and accepts only grants for the POC relay.

Create a private JSON file (mode 0600) with `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `SUBTRACT_BETA_EMAILS` (comma separated), `STRIPE_TEST_SECRET_KEY`, `STRIPE_TEST_WEBHOOK_SECRET`, and `STRIPE_TEST_PRICE_ID`. Configure Google's redirect URI as `https://poc.subtractos.com/auth/google/callback` and the Stripe test webhook endpoint as `https://poc.subtractos.com/stripe/webhook`. Use the subscription lifecycle and completed-checkout events listed in [the dashboard webhook handler](dashboard/src/billing.rs). Then run `python3 "$ops" open-dashboard "$dashboard_digest" "$private_configuration" --notarized-mac`. The operator moves secrets to SSM SecureString parameters. OpenTofu receives their ARNs.

For an invite-only pilot with checkout off, supply the same three Google and invite fields. Run `open-dashboard` with `--personal-pilot` for one email or `--team-pilot` for a comma-separated list in `SUBTRACT_BETA_EMAILS`. Each invited Google account can provision its own Computers. The dashboard requests only Google's basic identity scopes and enforces the invite list after Google sign-in. If only the SSM values changed, force a new ECS deployment so the dashboard tasks reload them.

To offer an ad hoc signed Apple Silicon preview to invited accounts, place `Subtract-Pilot-Preview-Apple-Silicon.zip` in the dashboard build context and pass `--preview-mac` with the pilot flag. The download requires sign-in. Pass `--notarized-mac` once the dashboard image includes the verified Mac ZIP.

## Acceptance

Use two allowlisted accounts. Each signs in and starts a Small Computer. Check that the other account cannot access its Computer, device grant, disk, or workspace endpoints. Pair both Macs, confirm that copying a grant to the other Mac is rejected, and verify that revoking an active device disconnects it. Resize one Computer, verify that its files persist, and confirm that Docker operates within the guest.

From a Bay Area Mac, open Grok Bot and use the same viewport and content for each test. Start the Mac client executable from Terminal with `SUBTRACT_LATENCY_TRACE=1` and redirect standard error to a private file. Capture at least 20 deliberate clicks after the path settles. Keep direct and DERP samples in different recordings. Run `python3 experiments/subtract-poc/measure_latency.py TRACE --route direct` (or `--route regional-derp`). The tool verifies the observed route and checks that p95 click-to-Metal submission is at most 100 ms. The timing ends at frame submission before monitor scanout.

## Bill and shut down

Run `python3 "$ops" cost-report YYYY-MM-DD YYYY-MM-DD` from an operator account that can read organization Cost Explorer. The ending date is exclusive. New activity can take time to appear.

Remove the four POC delegation records from the parent DNS zone before teardown. Run `python3 "$ops" poc-down --execute` with the same protected state directory. It freezes admissions, stops the Computers, verifies Aurora and per-Computer EBS backups, destroys the stack, and removes retained source volumes and runtime parameters. It records recovery snapshot IDs in `poc-down-receipt.json`. Keep that file and the AWS account. The retained recovery snapshots, including the Aurora final snapshot, continue to incur storage charges.
