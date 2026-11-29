#!/usr/bin/env bash
# Launch Ubuntu 26.04 LTS Minimal ARM64 with Subtract installed on first boot.
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: bash aws-minimal.sh KEY_PAIR SUBNET_ID SECURITY_GROUP_ID [AWS CLI options]

Launches one m7g.large (2 vCPU, 8 GiB RAM) with a 32 GiB encrypted gp3 disk.
Use a public subnet with internet access and a security group allowing SSH
from your IP. VNC stays on localhost and is reached through an SSH tunnel.
AWS credentials and a region must be configured, or pass --profile / --region.

Example:
  bash aws-minimal.sh my-key subnet-0123456789abcdef0 sg-0123456789abcdef0 --region us-west-2

Additional options are passed to aws ec2 run-instances, including --dry-run.
EOF
}

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  usage
  exit 0
fi
if [[ "$#" -lt 3 ]]; then
  usage >&2
  exit 2
fi
command -v aws >/dev/null 2>&1 || {
  echo 'Install and configure the AWS CLI before running this script.' >&2
  exit 1
}

key_name="$1"
subnet_id="$2"
security_group_id="$3"
shift 3

bootstrap=''
bootstrap_dir=''
trap 'if [[ -n "$bootstrap_dir" ]]; then rm -rf -- "$bootstrap_dir"; fi' EXIT

# Use the matching local bootstrap in a checkout; also support curl | bash.
if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
  script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
  if [[ -f "$script_dir/aws-user-data.sh" ]]; then
    bootstrap="$script_dir/aws-user-data.sh"
  fi
fi
if [[ -z "$bootstrap" ]]; then
  bootstrap_dir="$(mktemp -d)"
  bootstrap="$bootstrap_dir/aws-user-data.sh"
  curl --fail --show-error --silent --location --retry 5 \
    https://subtractos.com/aws-user-data.sh -o "$bootstrap"
fi
# Fail before creating an instance if the downloaded bootstrap is empty/invalid.
[[ -s "$bootstrap" ]] || { echo 'The user-data script is empty.' >&2; exit 1; }
bash -n "$bootstrap"

aws ec2 run-instances \
  --image-id resolve:ssm:/aws/service/canonical/ubuntu/server-minimal/26.04/stable/current/arm64/hvm/ebs-gp3/ami-id \
  --instance-type m7g.large \
  --count 1 \
  --key-name "$key_name" \
  --subnet-id "$subnet_id" \
  --security-group-ids "$security_group_id" \
  --associate-public-ip-address \
  --metadata-options HttpTokens=required \
  --block-device-mappings '[{"DeviceName":"/dev/sda1","Ebs":{"VolumeSize":32,"VolumeType":"gp3","Encrypted":true,"DeleteOnTermination":true}}]' \
  --user-data "file://$bootstrap" \
  --tag-specifications 'ResourceType=instance,Tags=[{Key=Name,Value=SubtractOS}]' \
  --query 'Instances[0].InstanceId' \
  --output text \
  "$@"
