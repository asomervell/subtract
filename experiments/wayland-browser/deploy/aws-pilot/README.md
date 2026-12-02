# Subtract team pilot on EC2

Run this pilot in a dedicated AWS Organizations member account. Filter the
payer's Cost Explorer by that linked account to see compute, IPv4, disk,
registry storage, and data transfer together. Stack resources also use the
`Project=subtract-team-pilot` tag.

The stack creates one ARM64 EC2 host with K3s. Each enrollment provisions a
fresh Kubernetes namespace, workspace container, persistent volume, and
Tailcat server that accepts the designated Mac's device key. The container
requests **1 vCPU and 2 GiB**,
and its limits are **4 vCPU and 16 GiB**. Burst capacity depends on spare host
resources. AWS meters the entire EC2 instance while it runs.

## Deploy

From the repository root, use the dedicated member account's AWS CLI profile
in Oregon. Deploy the team pilot on a fresh instance and disk in
`subtract-team-pilot`. Keep the previous pilot offline.

```sh
aws sts get-caller-identity --profile subtract-tailcat-pilot
aws cloudformation deploy --profile subtract-tailcat-pilot --region us-west-2 \
  --stack-name subtract-team-pilot \
  --template-file experiments/wayland-browser/deploy/aws-pilot/ec2.yaml \
  --capabilities CAPABILITY_IAM --tags Project=subtract-team-pilot
```

Build and push the ARM64 `cosmic-native` target from the
[workspace Compose configuration](../compose.yml) to the stack's private ECR
repository.

```sh
compose=experiments/wayland-browser/deploy/compose.yml
tag=$(git rev-parse --short HEAD)
DOCKER_DEFAULT_PLATFORM=linux/arm64 docker compose -f "$compose" build cosmic-native
registry=$(aws cloudformation describe-stacks --profile subtract-tailcat-pilot \
  --stack-name subtract-team-pilot \
  --query "Stacks[0].Outputs[?OutputKey=='Registry'].OutputValue | [0]" --output text)
aws ecr get-login-password --profile subtract-tailcat-pilot |
  docker login --username AWS --password-stdin "${registry%%/*}"
docker tag subtract-workspace-cosmic-native "$registry:$tag"
docker push "$registry:$tag"
```

After the host appears as Online in Systems Manager, stage the tagged image
and workspace services. The command prints the image digest to use for
enrollment.

```sh
pilot=experiments/wayland-browser/deploy/aws-pilot/admin.py
image=$(python3 "$pilot" --profile subtract-tailcat-pilot stage "$tag")
```

## Enroll a teammate

Send the generic Mac app to the teammate, then ask them to send you the device
code from their app. Confirm the code came from the intended teammate. Use an
unused loopback port and an output path in a private directory. The operator
tool allocates a workspace ID and saves an activation for that device with
mode 0600. If provisioning is interrupted, rerun with the same arguments and
output path to resume the same enrollment.

```sh
python3 "$pilot" --profile subtract-tailcat-pilot enroll \
  "$teammate_device_code" 20101 "$image" /path/to/private/teammate.activation
```

Send the activation privately to that teammate. It works only on the enrolled
Mac. Their app saves the device key and the activation in Keychain for Finder
relaunches. To suspend access, disable and stop the workspace's
`subtract-tailcat@WORKSPACE.service` on the host. [Mac client setup](../../native/tailcat-pilot/README.md)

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
