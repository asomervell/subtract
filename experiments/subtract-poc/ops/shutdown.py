"""Quiesce and remove the dedicated POC after retaining the data."""

import datetime
import fcntl
import json
import os
import re
import secrets
import time

from cloud import PLATFORM_NAMESPACE, REGION, execute


PROJECT = "subtract-poc"
MANAGED = "app.kubernetes.io/managed-by=subtract-poc"
VOLUME_FILTERS = (
    "Name=tag:Project,Values=subtract-poc",
    "Name=tag-key,Values=CSIVolumeName",
)


def kube(kubectl, *args, capture=False):
    return execute([*kubectl, "--request-timeout=15s", *args], capture=capture)


def kube_objects(kubectl, *args):
    return json.loads(kube(kubectl, "get", *args, "-o", "json", capture=True))["items"]


def await_condition(action, *, timeout=480, interval=4):
    limit = time.monotonic() + timeout
    while not action():
        if time.monotonic() >= limit:
            raise RuntimeError("Timed out waiting for the POC to quiesce.")
        time.sleep(interval)


def workspace_volumes(project, cluster):
    settings = project.aws("ec2", "describe-volumes", "--filters", *VOLUME_FILTERS,
                           f"Name=tag:eks:eks-cluster-name,Values={cluster}")
    return {item["VolumeId"]: item for item in settings["Volumes"]}


def still_running(kubectl):
    return any(pod.get("status", {}).get("phase") not in {"Failed", "Succeeded"}
               for pod in kube_objects(kubectl, "pods", "-A", "-l", MANAGED))


def quiesce(project, settings):
    with project.database(settings) as environment:
        execute(
            ["psql", "-X", "-v", "ON_ERROR_STOP=1", "-At"],
            data="UPDATE poc_control SET accepting = false WHERE singleton;",
            env=environment,
        )
    with project.cluster(settings) as kubectl:
        kube(kubectl, "delete", "deployment", "subtract-controller", "sandbox-warm",
             "-n", PLATFORM_NAMESPACE, "--ignore-not-found=true", "--timeout=90s")
        for app in kube_objects(kubectl, "deployments", "-A", "-l", MANAGED):
            name = app["metadata"]["name"]
            namespace = app["metadata"]["namespace"]
            kube(kubectl, "scale", f"deployment/{name}", "-n", namespace, "--replicas=0")
        await_condition(lambda: not still_running(kubectl))
        volumes = workspace_volumes(project, settings["cluster_name"])
        for volume in kube_objects(kubectl, "pv"):
            spec = volume["spec"]
            if not spec.get("storageClassName", "").startswith("subtract-gp3-member-"):
                continue
            handle = spec.get("csi", {}).get("volumeHandle")
            if handle not in volumes:
                raise ValueError(f"Computer disk {handle} is missing the expected AWS tags.")
        for service in kube_objects(kubectl, "services", "-A"):
            if service["spec"]["type"] == "LoadBalancer":
                remove_entry(kubectl, "service", service)
        for ingress in kube_objects(kubectl, "ingresses", "-A"):
            remove_entry(kubectl, "ingress", ingress)
    return sorted(volumes)


def remove_entry(kubectl, kind, item):
    metadata = item["metadata"]
    kube(kubectl, "delete", kind, metadata["name"], "-n", metadata["namespace"], "--timeout=120s")


def make_receipt(project, settings):
    prefix = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%d%H%M%S")
    return {
        "account_id": project.account,
        "region": REGION,
        "operation": f"{prefix}-{secrets.token_hex(4)}",
        "cluster": settings["cluster_name"],
        "database": settings["aurora_cluster_identifier"],
        "volumes": quiesce(project, settings),
        "snapshots": {},
    }


def load_receipt(path, project):
    receipt = json.loads(path.read_text())
    if (receipt["account_id"] != project.account or receipt["region"] != REGION
            or receipt["cluster"] != PROJECT or receipt["database"] != f"{PROJECT}-database"
            or not re.fullmatch(r"[0-9]{14}-[0-9a-f]{8}", receipt["operation"])
            or any(not re.fullmatch(r"vol-[0-9a-f]+", volume) for volume in receipt["volumes"])):
        raise ValueError("Shutdown receipt does not match this POC.")
    return receipt


def save_receipt(path, receipt):
    temporary = path.with_suffix(".tmp")
    descriptor = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(descriptor, "w") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    temporary.replace(path)


def database_snapshot(project, receipt):
    identifier = f'{PROJECT}-down-{receipt["operation"]}'
    snapshots = project.aws("rds", "describe-db-cluster-snapshots",
                            "--db-cluster-identifier", receipt["database"], "--snapshot-type",
                            "manual")["DBClusterSnapshots"]
    existing = next((item for item in snapshots if item["DBClusterSnapshotIdentifier"] == identifier), None)
    if existing is None:
        project.aws("rds", "create-db-cluster-snapshot", "--db-cluster-identifier",
                    receipt["database"], "--db-cluster-snapshot-identifier", identifier)
    project.aws("rds", "wait", "db-cluster-snapshot-available", "--db-cluster-snapshot-identifier",
                identifier)
    return identifier


def volume_snapshot(project, volume, operation):
    tag = f"{operation}-{volume}"
    matches = project.aws("ec2", "describe-snapshots", "--owner-ids", "self", "--filters",
                          f"Name=tag:SubtractShutdown,Values={tag}")["Snapshots"]
    if len(matches) > 1 or any(item["VolumeId"] != volume for item in matches):
        raise ValueError(f"Unexpected recovery snapshots for {volume}.")
    snapshot = matches[0] if matches else project.aws(
        "ec2", "create-snapshot", "--volume-id", volume, "--description",
        f"Subtract POC Computer disk shutdown {operation}", "--tag-specifications",
        f"ResourceType=snapshot,Tags=[{{Key=Project,Value={PROJECT}}},"
        f"{{Key=SubtractShutdown,Value={tag}}}]",
    )
    project.aws("ec2", "wait", "snapshot-completed", "--snapshot-ids", snapshot["SnapshotId"])
    return snapshot["SnapshotId"]


def backups(project, path, receipt):
    if "aurora_snapshot" not in receipt:
        receipt["aurora_snapshot"] = database_snapshot(project, receipt)
        save_receipt(path, receipt)
    for volume in receipt["volumes"]:
        if volume not in receipt["snapshots"]:
            receipt["snapshots"][volume] = volume_snapshot(project, volume, receipt["operation"])
            save_receipt(path, receipt)
    verify_backups(project, receipt)


def verify_backups(project, receipt):
    snapshot_id = receipt["aurora_snapshot"]
    snapshot, = project.aws("rds", "describe-db-cluster-snapshots",
                            "--db-cluster-snapshot-identifier", snapshot_id)["DBClusterSnapshots"]
    if (snapshot["Status"] != "available" or snapshot["DBClusterIdentifier"] != receipt["database"]
            or not snapshot["StorageEncrypted"]):
        raise ValueError("The expected encrypted Aurora backup is unavailable.")
    if not receipt["volumes"]:
        return
    snapshots = project.aws("ec2", "describe-snapshots", "--owner-ids", "self",
                            "--snapshot-ids", *receipt["snapshots"].values())["Snapshots"]
    verified = {snap["VolumeId"]: snap["SnapshotId"] for snap in snapshots
                if snap["State"] == "completed" and snap["Encrypted"]}
    if verified != receipt["snapshots"] or verified.keys() != set(receipt["volumes"]):
        raise ValueError("One or more Computer disks lack a verified encrypted EBS backup.")


def destroy(project, path, receipt):
    plan = project.directory / "poc-down.tfplan"
    if "infrastructure_removed" not in receipt:
        project.tofu("plan", "-destroy", "-input=false", f"-state={project.state}",
                     f"-out={plan}", f"-var=expected_account_id={project.account}")
        project.tofu("apply", "-input=false", f"-state={project.state}", str(plan))
        receipt["infrastructure_removed"] = True
        save_receipt(path, receipt)
        plan.unlink(missing_ok=True)
    remaining = workspace_volumes(project, receipt["cluster"])
    if not remaining.keys() <= receipt["snapshots"].keys():
        raise ValueError("An unrecorded Computer disk remains. It was preserved.")
    for volume in sorted(remaining):
        project.aws("ec2", "wait", "volume-available", "--volume-ids", volume)
        project.aws("ec2", "delete-volume", "--volume-id", volume)
    if remaining:
        project.aws("ec2", "wait", "volume-deleted", "--volume-ids", *sorted(remaining))
    runtime = project.aws("ssm", "describe-parameters", "--parameter-filters",
                          "Key=Path,Option=Recursive,Values=/subtract-poc/runtime")["Parameters"]
    names = [parameter["Name"] for parameter in runtime
             if parameter["Name"].startswith("/subtract-poc/runtime/")]
    for start in range(0, len(names), 10):
        project.aws("ssm", "delete-parameters", "--names", *names[start:start + 10])
    receipt["complete"] = True
    save_receipt(path, receipt)


def poc_down(project):
    path = project.directory / "poc-down-receipt.json"
    lock = project.directory / "poc-down.lock"
    descriptor = os.open(lock, os.O_WRONLY | os.O_CREAT, 0o600)
    with os.fdopen(descriptor, "w") as file:
        fcntl.flock(file.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        if path.exists():
            receipt = load_receipt(path, project)
        else:
            receipt = make_receipt(project, project.outputs())
            save_receipt(path, receipt)
        if not receipt.get("complete"):
            backups(project, path, receipt)
            destroy(project, path, receipt)
    print(f"Recovery snapshots and shutdown receipt: {path}")
