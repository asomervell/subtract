#!/usr/bin/env python3
"""Stage the EC2 team pilot and enroll Mac devices through Systems Manager."""

import argparse
import base64
import io
import json
import os
import re
import shlex
import subprocess
import sys
import tarfile
import tempfile
import time
import uuid
from pathlib import Path


HERE = Path(__file__).resolve().parent
FORMAT_ACTIVATION = HERE.parent.parent / "native" / "tailcat-pilot" / "create-activation.py"
STACK = "subtract-team-pilot"
HOST_DIR = "/opt/subtract-pilot"
HOST_FILES = (
    "provision-workspace.sh",
    "render-workspace.sh",
    "stage-tailcat-key.sh",
    "subtract-port-forward@.service",
    "subtract-tailcat@.service",
    "workspace.yaml",
    "workspace-seccomp.py",
)


def capture(*command, **options):
    return subprocess.check_output(command, **options)


def workspace_for_request(output, public_key, port, image):
    pending = output.with_name(f".{output.name}.request.json")
    details = {"device": public_key, "port": port, "image": image}
    if not pending.exists():
        request = {"workspace": f"member-{uuid.uuid4().hex}", **details}
        with tempfile.NamedTemporaryFile(mode="w", dir=output.parent) as scratch:
            json.dump(request, scratch)
            scratch.flush()
            try:
                os.link(scratch.name, pending)
            except FileExistsError:
                pass
    claimed = json.loads(pending.read_text())
    name = claimed.get("workspace") if isinstance(claimed, dict) else None
    if (
        not isinstance(name, str)
        or not re.fullmatch(r"member-[a-f0-9]{32}", name)
        or any(claimed.get(key) != value for key, value in details.items())
    ):
        raise ValueError(f"The enrollment associated with {output} has different settings.")
    return name


class Pilot:
    def __init__(self, profile):
        self.aws = ("aws", "--profile", profile, "--no-cli-pager", "--output", "json")
        response = json.loads(capture(*self.aws, "cloudformation", "describe-stacks", "--stack-name", STACK))
        outputs = {item["OutputKey"]: item["OutputValue"] for item in response["Stacks"][0]["Outputs"]}
        self.instance = outputs["InstanceId"]
        self.registry = outputs["Registry"]
        self.region = response["Stacks"][0]["StackId"].split(":")[3]

    def run_on_host(self, script, label):
        command = json.loads(capture(
            *self.aws, "ssm", "send-command", "--instance-ids", self.instance,
            "--document-name", "AWS-RunShellScript", "--comment", label,
            "--parameters", json.dumps({"commands": [script], "executionTimeout": ["600"]}),
        ))
        command_id = command["Command"]["CommandId"]
        print(f"{label} ({command_id})", file=sys.stderr, flush=True)
        for _ in range(130):
            result = subprocess.run(
                (*self.aws, "ssm", "get-command-invocation", "--command-id", command_id,
                 "--instance-id", self.instance),
                capture_output=True,
                check=False,
            )
            if result.returncode:
                if b"InvocationDoesNotExist" not in result.stderr:
                    raise RuntimeError(result.stderr.decode().strip())
            else:
                invocation = json.loads(result.stdout)
                if invocation["Status"] == "Success":
                    return invocation["StandardOutputContent"]
                if invocation["Status"] not in {"Pending", "InProgress", "Delayed"}:
                    raise RuntimeError(
                        f"{label}: {invocation['Status']}\n{invocation['StandardErrorContent']}"
                    )
            time.sleep(5)
        raise RuntimeError(f"Command {command_id} is still running or unreachable.")

    def stage(self, tag):
        repository = self.registry.split("/", 1)[1]
        response = json.loads(capture(
            *self.aws, "ecr", "describe-images", "--repository-name", repository,
            "--image-ids", f"imageTag={tag}",
        ))
        image = f"{self.registry}@{response['imageDetails'][0]['imageDigest']}"
        archive = io.BytesIO()
        with tarfile.open(fileobj=archive, mode="w:gz") as tar:
            for name in HOST_FILES:
                tar.add(HERE / name, arcname=name)
            tar.add(HERE.parent / "chromium-seccomp.json", arcname="chromium-seccomp.json")
        payload = base64.b64encode(archive.getvalue()).decode()
        script = f"""#!/bin/bash
set -euo pipefail
cloud-init status --wait >&2 || systemctl is-active --quiet k3s
install -d -m 0755 {HOST_DIR}
printf '%s' {shlex.quote(payload)} | base64 -d | tar -xz -C {HOST_DIR}
install -d -m 0755 /var/lib/kubelet/seccomp
python3 {HOST_DIR}/workspace-seccomp.py {HOST_DIR}/chromium-seccomp.json > /var/lib/kubelet/seccomp/subtract-workspace.json
chmod 0644 /var/lib/kubelet/seccomp/subtract-workspace.json
install -m 0644 {HOST_DIR}/subtract-*@.service /etc/systemd/system/
install -Dm 0755 {HOST_DIR}/stage-tailcat-key.sh /usr/local/libexec/subtract-stage-tailcat-key
systemctl daemon-reload
token=$(aws ecr get-login-password --region {shlex.quote(self.region)})
k3s crictl pull --creds "AWS:$token" {shlex.quote(image)}
"""
        self.run_on_host(script, "Stage Subtract workspace runtime")
        print(image)

    def enroll(self, public_key, port, image, output):
        if not re.fullmatch(r"nodekey:[a-f0-9]{64}", public_key) or public_key.endswith("0" * 64):
            raise ValueError("Use the public device code copied from the teammate's Mac app.")
        if not 20000 <= port <= 29999:
            raise ValueError("Use a loopback port from 20000 to 29999.")
        if not re.fullmatch(re.escape(self.registry) + r"@sha256:[a-f0-9]{64}", image):
            raise ValueError("Use the immutable image reference printed by stage.")
        if output.exists() or output.is_symlink():
            raise ValueError(f"Activation already exists at {output}.")
        name = workspace_for_request(output, public_key, port, image)
        with tempfile.TemporaryDirectory(prefix="subtract-activation.") as directory:
            root = Path(directory)
            decrypt_key = root / "response.pem"
            subprocess.run(
                ("openssl", "genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048", "-out", str(decrypt_key)),
                check=True, stderr=subprocess.DEVNULL,
            )
            encrypt_key = base64.b64encode(capture("openssl", "pkey", "-in", str(decrypt_key), "-pubout"))
            command = shlex.join(("bash", f"{HOST_DIR}/provision-workspace.sh", name, str(port), image, public_key))
            script = f"""#!/bin/bash
set -euo pipefail
umask 077
{command} >&2
key=$(mktemp)
trap 'rm -f "$key"' EXIT
printf '%s' {shlex.quote(encrypt_key.decode())} | base64 -d > "$key"
openssl pkeyutl -encrypt -pubin -inkey "$key" -pkeyopt rsa_padding_mode:oaep \
    -in /run/subtract-tailcat-{name}/address | base64 -w0
"""
            response = self.run_on_host(script, f"Provision Subtract workspace {name}")
            encrypted = base64.b64decode(response.strip(), validate=True)
            address = subprocess.run(
                ("openssl", "pkeyutl", "-decrypt", "-inkey", str(decrypt_key), "-pkeyopt", "rsa_padding_mode:oaep"),
                input=encrypted, capture_output=True, check=True,
            ).stdout
            address_file = root / "address"
            address_file.write_bytes(address)
            subprocess.run(
                (sys.executable, str(FORMAT_ACTIVATION), str(address_file), public_key, name, str(output)),
                check=True,
            )
        print(f"Workspace {name} is ready for the enrolled Mac. Send {output} privately to its intended recipient.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", required=True, help="AWS CLI profile for the dedicated member account")
    commands = parser.add_subparsers(dest="action", required=True)
    stage = commands.add_parser("stage")
    stage.add_argument("tag", help="Image tag pushed to this pilot stack's private registry")
    enroll = commands.add_parser("enroll")
    enroll.add_argument("device_code", help="Public device code from the recipient's Mac")
    enroll.add_argument("port", type=int)
    enroll.add_argument("image")
    enroll.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        pilot = Pilot(args.profile)
        if args.action == "stage":
            pilot.stage(args.tag)
        else:
            pilot.enroll(args.device_code, args.port, args.image, args.output)
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
