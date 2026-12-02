#!/usr/bin/env python3
"""Operate the isolated Subtract POC in Northern California."""

import argparse
import base64
import csv
import json
import os
import re
import secrets
import shlex
import socket
import subprocess
import sys
import tempfile
import urllib.parse

from cloud import POC, PLATFORM_NAMESPACE, REGION, RDS_CA_URL, RDS_CONTAINER_CA, Project, execute
from shutdown import poc_down


ROLES = ("dashboard", "controller", "relay")
IMAGE_ROLES = ("dashboard", "provisioner", "workspace", "gateway", "derper")
PARAMETERS = "/subtract-poc/runtime/"
DOCKER_CONFIGURATION = "/etc/subtract-poc"


def runtime_name(name):
    return f"{PARAMETERS}{name}"


def psql(environment, statement, *, capture=False):
    return execute(["psql", "-X", "-v", "ON_ERROR_STOP=1", "-At"], data=statement, env=environment, capture=capture)


def configure_database(project):
    settings = project.outputs()
    with project.database(settings) as connection:
        psql(connection, (POC / "schema.sql").read_text(), capture=True)
        for role in ROLES:
            user = f"subtract_{role}"
            parameter = runtime_name(f"{role}-database-url")
            dsn = project.get_parameter(parameter)
            if dsn is None:
                password = secrets.token_urlsafe(32)
                options = urllib.parse.urlencode({"sslmode": "verify-full", "sslrootcert": RDS_CONTAINER_CA})
                dsn = f"postgresql://{user}:{password}@{settings['aurora_endpoint']}:5432/{settings['database_name']}?{options}"
                project.put_parameter(parameter, dsn)
            parsed = urllib.parse.urlsplit(dsn)
            password = parsed.password or ""
            if not re.fullmatch(r"[A-Za-z0-9_-]{32,64}", password) or parsed.username != user or \
                    parsed.hostname != settings["aurora_endpoint"] or parsed.path != f"/{settings['database_name']}":
                raise ValueError(f"POC parameter {parameter} refers to a different database or role.")
            # Generated passwords are restricted to ASCII URL-safe characters.
            psql(connection, f"ALTER ROLE {user} LOGIN PASSWORD '{password}';", capture=True)
            print(f"Configured {user}.")
        if project.get_parameter(runtime_name("app-key")) is None:
            encoded = base64.b64encode(secrets.token_bytes(32)).decode()
            project.put_parameter(runtime_name("app-key"), f"base64:{encoded}")


def image_ref(project, role, digest):
    if not re.fullmatch(r"sha256:[a-f0-9]{64}", digest):
        raise ValueError("Use an immutable ECR SHA-256 image digest.")
    return f"{project.account}.dkr.ecr.{REGION}.amazonaws.com/subtract-poc/{role}@{digest}"


def publish(project, role, local_image, tag):
    if not re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_.-]{0,100}", tag):
        raise ValueError("Choose an OCI tag of up to 101 characters.")
    architecture = execute(["docker", "image", "inspect", "--format", "{{.Os}}/{{.Architecture}}", local_image],
                           capture=True).strip()
    if architecture != "linux/arm64":
        raise ValueError("The POC deploys Linux ARM64 images.")
    registry = f"{project.account}.dkr.ecr.{REGION}.amazonaws.com"
    repository = f"subtract-poc/{role}"
    existing = project.aws("ecr", "batch-get-image", "--repository-name", repository,
                           "--image-ids", f"imageTag={tag}")["images"]
    if existing:
        local_id = execute(["docker", "image", "inspect", "--format", "{{.Id}}", local_image], capture=True).strip()
        published_config = json.loads(existing[0]["imageManifest"]).get("config", {}).get("digest")
        if published_config != local_id:
            raise ValueError("The existing immutable tag refers to a different local image.")
        print(image_ref(project, role, existing[0]["imageId"]["imageDigest"]))
        return
    docker_host = os.environ.get("DOCKER_HOST") or execute(
        ["docker", "context", "inspect", "--format", "{{.Endpoints.docker.Host}}"], capture=True
    ).strip()
    with tempfile.TemporaryDirectory(prefix="docker-poc-", dir=project.directory) as config:
        environment = {**os.environ, "DOCKER_CONFIG": config, "DOCKER_HOST": docker_host}
        environment.pop("DOCKER_CONTEXT", None)
        password = execute(project.aws_command("ecr", "get-login-password"), capture=True).strip()
        token = base64.b64encode(f"AWS:{password}".encode()).decode()
        config_path = os.path.join(config, "config.json")
        descriptor = os.open(config_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(descriptor, "w") as credentials:
            json.dump({"auths": {registry: {"auth": token}}}, credentials)
        target = f"{registry}/{repository}:{tag}"
        execute(["docker", "tag", local_image, target], env=environment)
        execute(["docker", "push", target], env=environment, capture=True)
    images = project.aws("ecr", "describe-images", "--repository-name", repository,
                         "--image-ids", f"imageTag={tag}")["imageDetails"]
    print(image_ref(project, role, images[0]["imageDigest"]))


def apply_kube(kubectl, manifest):
    execute([*kubectl, "apply", "-f", "-"], data=manifest)


def bootstrap_cluster(project):
    settings = project.outputs()
    with project.cluster(settings) as kubectl:
        apply_kube(kubectl, settings["kubernetes_bootstrap"])


def deploy_controller(project, provisioner, workspace, gateway):
    settings = project.outputs()
    dsn = project.get_parameter(runtime_name("controller-database-url"))
    if not dsn:
        raise ValueError("Configure the database before deploying the provisioner.")
    config = {"apiVersion": "v1", "kind": "List", "items": [
        {"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": PLATFORM_NAMESPACE}},
        {"apiVersion": "v1", "kind": "ConfigMap", "metadata": {
            "name": "subtract-controller-config", "namespace": PLATFORM_NAMESPACE,
        }, "data": {
            "WORKSPACE_IMAGE": image_ref(project, "workspace", workspace),
            "GATEWAY_IMAGE": image_ref(project, "gateway", gateway),
            "SUBTRACT_RELAY_HOST": settings["relay_host"],
            "SUBTRACT_RELAY_IPV4": settings["relay_ip"],
            "PRIVATE_CIDRS": "10.42.0.0/16,172.20.0.0/16",
        }},
        {"apiVersion": "v1", "kind": "Secret", "metadata": {
            "name": "subtract-controller-connection", "namespace": PLATFORM_NAMESPACE,
        }, "stringData": {"DATABASE_URL": dsn}},
    ]}
    manifest = (POC / "controller/kubernetes.yaml").read_text()
    if "CONTROLLER_IMAGE" not in manifest:
        raise ValueError("The controller image placeholder is missing.")
    with project.cluster(settings) as kubectl:
        apply_kube(kubectl, json.dumps(config))
        apply_kube(kubectl, manifest.replace("CONTROLLER_IMAGE", image_ref(project, "provisioner", provisioner)))


def install_relay(project, digest):
    settings = project.outputs()
    image = image_ref(project, "derper", digest)
    registry = image.split("/", 1)[0]
    host = settings["relay_host"]
    script = f"""#!/bin/bash
set -euo pipefail
umask 077
dnf install -y docker
systemctl enable --now docker
install -d -m 0700 {DOCKER_CONFIGURATION} /var/lib/derper
curl --fail --silent --show-error --retry 3 {shlex.quote(RDS_CA_URL)} \
    -o {RDS_CONTAINER_CA}
chmod 0644 {RDS_CONTAINER_CA}
value=$(aws ssm get-parameter --region {REGION} --with-decryption \
    --name {runtime_name('relay-database-url')} --query Parameter.Value --output text)
printf 'DATABASE_URL=%s\\nRELAY_HOST=%s\\n' "$value" {shlex.quote(host)} > {DOCKER_CONFIGURATION}/relay.env
unset value
export DOCKER_CONFIG
DOCKER_CONFIG=$(mktemp -d)
trap 'rm -rf -- "$DOCKER_CONFIG"' EXIT
aws ecr get-login-password --region {REGION} | docker login --username AWS --password-stdin {registry}
docker pull {image}
if docker container inspect subtract-poc-derper >/dev/null 2>&1; then
    docker container rm --force subtract-poc-derper
fi
docker run -d --name subtract-poc-derper --restart unless-stopped --network host \
    --env-file {DOCKER_CONFIGURATION}/relay.env \
    --mount type=bind,src=/var/lib/derper,dst=/var/lib/derper \
    --mount type=bind,src={RDS_CONTAINER_CA},dst={RDS_CONTAINER_CA},readonly {image}
denied=$(printf '{{"NodePublic":"nodekey:%064d"}}' 1 | curl --fail --silent --show-error \
    --retry 15 --retry-all-errors --retry-delay 1 --max-time 4 \
    -H 'Content-Type: application/json' --data-binary @- http://127.0.0.1:9765/admit)
test "$denied" = '{{"Allow":false}}'
"""
    project.command_on_relay(settings, "Install Subtract POC DERP relay", script)
    print("Relay started and denied an unregistered device over its private verifier.")


def apply_settings(project, settings):
    with tempfile.NamedTemporaryFile(mode="w", suffix=".tfvars.json", dir=project.directory) as variables, \
            tempfile.TemporaryDirectory(prefix="deployment-", dir=project.directory) as directory:
        json.dump({"expected_account_id": project.account, **settings}, variables)
        variables.flush()
        plan = os.path.join(directory, "deploy.tfplan")
        project.tofu("plan", "-input=false", f"-state={project.state}", f"-out={plan}",
                     f"-var-file={variables.name}")
        project.tofu("apply", "-input=false", f"-state={project.state}", plan)


def verify_relay_dns(settings):
    addresses = socket.getaddrinfo(settings["relay_host"], 443, socket.AF_INET, socket.SOCK_STREAM)
    if {result[4][0] for result in addresses} != {settings["relay_ip"]}:
        raise ValueError("Relay DNS does not resolve exclusively to the Subtract POC relay.")


def open_relay(project):
    settings = project.outputs()
    if settings.get("dashboard_url"):
        raise ValueError("The dashboard is already live. Reuse its deployment configuration.")
    verify_relay_dns(settings)
    project.command_on_relay(settings, "Verify Subtract POC DERP relay", """#!/bin/bash
set -eu
denied=$(printf '{"NodePublic":"nodekey:%064d"}' 1 | curl --fail --silent --show-error --max-time 4 \
    -H 'Content-Type: application/json' --data-binary @- http://127.0.0.1:9765/admit)
test "$denied" = '{"Allow":false}'
""")
    apply_settings(project, {"enable_relay_endpoint": True})


def dashboard_settings(
    project, digest, config, *, personal_pilot, team_pilot=False, notarized_mac=False, preview_mac=False,
):
    image = image_ref(project, "dashboard", digest)
    if personal_pilot and team_pilot:
        raise ValueError("Choose one invite-only pilot mode.")
    invite_only = personal_pilot or team_pilot
    if preview_mac and (not invite_only or notarized_mac):
        raise ValueError("The Mac preview is available only in an invite-only pilot.")
    email = r"[^,\s@]+@[^,\s@]+"
    required = {
        "GOOGLE_CLIENT_ID": r"[A-Za-z0-9_-]+\.apps\.googleusercontent\.com",
        "GOOGLE_CLIENT_SECRET": r"[A-Za-z0-9_-]{10,256}",
        "SUBTRACT_BETA_EMAILS": email if personal_pilot else rf"{email}(?:,\s*{email})*",
    }
    if not invite_only:
        if not notarized_mac:
            raise ValueError("The checkout deployment requires a verified notarized Mac archive.")
        required = {
            **required,
            "STRIPE_TEST_SECRET_KEY": r"sk_test_[A-Za-z0-9_]{16,256}",
            "STRIPE_TEST_WEBHOOK_SECRET": r"whsec_[A-Za-z0-9_]{16,256}",
            "STRIPE_TEST_PRICE_ID": r"price_[A-Za-z0-9_]{8,100}",
        }
    if not isinstance(config, dict) or set(config) != required.keys():
        raise ValueError("Dashboard configuration must contain exactly the documented fields.")
    for key, pattern in required.items():
        if not isinstance(config[key], str) or not re.fullmatch(pattern, config[key]):
            raise ValueError(f"Invalid dashboard setting {key}.")
    secrets = {"APP_KEY": "app-key", "DATABASE_URL": "dashboard-database-url"}
    for key in ("GOOGLE_CLIENT_SECRET", "SUBTRACT_BETA_EMAILS",
                "STRIPE_TEST_SECRET_KEY", "STRIPE_TEST_WEBHOOK_SECRET"):
        if key in config:
            name = key.lower().replace("_", "-")
            project.put_parameter(runtime_name(name), config[key], overwrite=True)
            secrets[key] = name
    arns = {key: f"arn:aws:ssm:{REGION}:{project.account}:parameter{runtime_name(name)}"
            for key, name in secrets.items()}
    environment = {key: value for key, value in config.items() if key not in secrets}
    if notarized_mac:
        environment["MAC_DOWNLOAD_FILE"] = "/opt/subtract-download/Subtract-Team-Pilot.zip"
    elif preview_mac:
        environment["MAC_DOWNLOAD_FILE"] = "/opt/subtract-download/Subtract-Pilot-Preview-Apple-Silicon.zip"
    return {
        "enable_relay_endpoint": True,
        "enable_public_endpoints": True,
        "dashboard_image": image,
        "dashboard_environment": environment,
        "dashboard_secret_parameters": arns,
    }


def open_dashboard(
    project, digest, configuration, *, personal_pilot, team_pilot=False, notarized_mac=False, preview_mac=False,
):
    settings = project.outputs()
    verify_relay_dns(settings)
    execute(["curl", "--fail", "--silent", "--show-error", "--max-time", "15",
             f"https://{settings['relay_host']}/derp/probe"], capture=True)
    with open(configuration) as file:
        if os.fstat(file.fileno()).st_mode & 0o077:
            raise ValueError("Use a dashboard configuration file readable only by its owner.")
        config = json.load(file)
    apply_settings(project, dashboard_settings(
        project, digest, config, personal_pilot=personal_pilot, team_pilot=team_pilot,
        notarized_mac=notarized_mac, preview_mac=preview_mac,
    ))


def cost_report(project, start, end):
    response = project.aws("ce", "get-cost-and-usage", "--time-period", f"Start={start},End={end}",
                           "--granularity", "DAILY", "--metrics", "UnblendedCost",
                           "--group-by", "Type=DIMENSION,Key=SERVICE", "--filter",
                           json.dumps({"Dimensions": {"Key": "LINKED_ACCOUNT", "Values": [project.account]}}),
                           profile=os.environ.get("SUBTRACT_POC_PAYER_PROFILE", "subtract-pilot-admin"))
    writer = csv.writer(sys.stdout)
    writer.writerow(["date", "service", "amount", "currency", "estimated"])
    for day in response["ResultsByTime"]:
        for group in day["Groups"]:
            amount = group["Metrics"]["UnblendedCost"]
            writer.writerow([day["TimePeriod"]["Start"], group["Keys"][0], amount["Amount"],
                             amount["Unit"], day["Estimated"]])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    sub.add_parser("configure-database")
    sub.add_parser("bootstrap-cluster")
    images = sub.add_parser("publish")
    images.add_argument("role", choices=IMAGE_ROLES)
    images.add_argument("local_image")
    images.add_argument("tag")
    controller = sub.add_parser("deploy-controller")
    controller.add_argument("provisioner_digest")
    controller.add_argument("workspace_digest")
    controller.add_argument("gateway_digest")
    relay = sub.add_parser("install-relay")
    relay.add_argument("digest")
    sub.add_parser("open-relay")
    dashboard = sub.add_parser("open-dashboard")
    dashboard.add_argument("digest")
    dashboard.add_argument("configuration")
    mac_download = dashboard.add_mutually_exclusive_group()
    mac_download.add_argument("--notarized-mac", action="store_true",
                              help="Confirm the dashboard image embeds the verified notarized Mac archive.")
    mac_download.add_argument("--preview-mac", action="store_true",
                              help="Offer the ad hoc signed Mac archive to invite-only pilot accounts.")
    pilot = dashboard.add_mutually_exclusive_group()
    pilot.add_argument("--personal-pilot", action="store_true",
                       help="Allow one Google tester to provision Computers without checkout.")
    pilot.add_argument("--team-pilot", action="store_true",
                       help="Allow named Google testers to provision their own Computers without checkout.")
    costs = sub.add_parser("cost-report")
    costs.add_argument("start")
    costs.add_argument("end")
    down = sub.add_parser("poc-down")
    down.add_argument("--execute", action="store_true", required=True,
                      help="Freeze the POC, preserve recovery snapshots, and remove its infrastructure.")
    options = parser.parse_args()
    if options.action == "open-dashboard" and not (options.personal_pilot or options.team_pilot or options.notarized_mac):
        dashboard.error("choose --personal-pilot, --team-pilot, or provide a notarized build for checkout")
    try:
        project = Project()
        actions = {
            "configure-database": (configure_database, ()),
            "bootstrap-cluster": (bootstrap_cluster, ()),
            "publish": (publish, tuple(getattr(options, name, None) for name in ("role", "local_image", "tag"))),
            "deploy-controller": (deploy_controller, tuple(getattr(options, name, None) for name in
                                  ("provisioner_digest", "workspace_digest", "gateway_digest"))),
            "install-relay": (install_relay, (getattr(options, "digest", None),)),
            "open-relay": (open_relay, ()),
            "open-dashboard": (lambda digest, config: open_dashboard(
                project, digest, config, personal_pilot=options.personal_pilot, team_pilot=options.team_pilot,
                notarized_mac=options.notarized_mac, preview_mac=options.preview_mac),
                (getattr(options, "digest", None), getattr(options, "configuration", None))),
            "cost-report": (cost_report, (getattr(options, "start", None), getattr(options, "end", None))),
            "poc-down": (poc_down, ()),
        }
        action, arguments = actions[options.action]
        action(project, *arguments)
    except (OSError, KeyError, ValueError, RuntimeError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
