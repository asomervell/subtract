# Subtract Tailcat pilot on EC2

Run this pilot in a dedicated AWS Organizations member account. Filter the
payer's Cost Explorer by that linked account to see compute, IPv4, disk,
registry storage, and data transfer together. Stack resources also use the
`Project=subtract-tailcat-pilot` tag.

The stack creates one ARM64 EC2 host with K3s. Each invitation provisions a
separate Kubernetes namespace, workspace container, persistent volume claim,
and allowlisted Tailcat identity. The container requests **1 vCPU and 2 GiB**,
and its limits are **4 vCPU and 16 GiB**. Burst capacity depends on spare host
resources. AWS meters the entire EC2 instance while it runs.

## Deploy

From the repository root, use the dedicated member account's AWS CLI profile
in Oregon.

```sh
aws sts get-caller-identity --profile subtract-tailcat-pilot
aws cloudformation deploy --profile subtract-tailcat-pilot --region us-west-2 \
  --stack-name subtract-tailcat-pilot \
  --template-file experiments/wayland-browser/deploy/aws-pilot/ec2.yaml \
  --capabilities CAPABILITY_IAM --tags Project=subtract-tailcat-pilot
```

Build and push the ARM64 `cosmic-native` target from the
[workspace Compose configuration](../compose.yml) to the stack's private ECR
repository.

```sh
compose=experiments/wayland-browser/deploy/compose.yml
tag=$(git rev-parse --short HEAD)
DOCKER_DEFAULT_PLATFORM=linux/arm64 docker compose -f "$compose" build cosmic-native
registry=$(aws cloudformation describe-stacks --profile subtract-tailcat-pilot \
  --stack-name subtract-tailcat-pilot \
  --query "Stacks[0].Outputs[?OutputKey=='Registry'].OutputValue | [0]" --output text)
aws ecr get-login-password --profile subtract-tailcat-pilot |
  docker login --username AWS --password-stdin "${registry%%/*}"
docker tag subtract-workspace-cosmic-native "$registry:$tag"
docker push "$registry:$tag"
```

After the host appears as Online in Systems Manager, stage the tagged image
and workspace services. The command prints the image digest to use when
issuing keys.

```sh
pilot=experiments/wayland-browser/deploy/aws-pilot/admin.py
image=$(python3 "$pilot" --profile subtract-tailcat-pilot stage "$tag")
```

## Invite

Choose an unused workspace name and loopback port for each recipient. Run the
command on the operator machine with the Tailcat 0.8 CLI. Keep the files in a
private directory. The command returns the invitation through an encrypted
SSM response and saves it with mode 0600.

```sh
python3 "$pilot" --profile subtract-tailcat-pilot invite \
  andrew 20101 "$image" /path/to/private/andrew.key
python3 "$pilot" --profile subtract-tailcat-pilot invite \
  tester 20102 "$image" /path/to/private/tester.key
```

Give each person the [Mac pilot app](../../native/tailcat-pilot/README.md) and
send their key privately. They enter it once. Finder launches use the saved
Keychain credential. The invitation is a reusable bearer credential.
To suspend its access, disable and stop that workspace's
`subtract-tailcat@NAME.service` on the node.

Grok Bot and Firefox run in the Linux workspace. Subtract runs on the Mac.
The EC2 firewall accepts no inbound connections. Systems Manager handles
administration and Tailcat can use an outbound relay if direct UDP is
unavailable. The app listens on a Mac loopback port.

This pilot shares a host kernel across trusted testers. Workspace claims use
K3s local storage on the encrypted root disk. They survive pod recreation and
instance stop, and their requested size does not impose a filesystem quota.
Copy any workspace data you want to keep before terminating the EC2 host or
deleting its stack. Stopping the instance ends running apps and keeps disk and
ECR storage allocated.
