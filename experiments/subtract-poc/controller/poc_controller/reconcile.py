"""Idempotent Computer lifecycle and trusted Tailcat reconciliation."""

from base64 import b64decode
from dataclasses import dataclass
import json
from ipaddress import IPv4Address
import os
import re
import subprocess
import time
from uuid import uuid4

from .capacity import assign_node, node_ready
from .kube import OwnershipError
from . import resources as resource
from .sandbox import attach_policy


START_DEADLINE = 600
KEYGEN = "/usr/local/bin/poc-gateway"
SHUTDOWN = "The proof of concept is shutting down"
NODE_KEY = re.compile(r"nodekey:[0-9a-f]{64}")

# Deployment metadata persists this transition across controller restarts. The
# operation annotation is copied to pods, so old pods can't satisfy readiness.
OPERATION = resource.ANNOTATION + "operation"
GENERATION = resource.ANNOTATION + "generation"
SIZE = resource.ANNOTATION + "size"
DEADLINE = resource.ANNOTATION + "deadline"
ROLLBACK_SIZE = resource.ANNOTATION + "rollback-size"
ROLLBACK_NODE = resource.ANNOTATION + "rollback-node"
FAILED = resource.ANNOTATION + "failed"
HEALTHY = resource.ANNOTATION + "healthy"
HOST = "kubernetes.io/hostname"
ZONE = "topology.kubernetes.io/zone"


@dataclass(frozen=True)
class Settings:
    workspace_image: str
    gateway_image: str
    relay_host: str
    relay_ipv4: str
    private_cidrs: tuple

    @classmethod
    def from_env(cls):
        return cls(
            resource.pinned_image(os.environ["WORKSPACE_IMAGE"]),
            resource.pinned_image(os.environ["GATEWAY_IMAGE"]),
            os.environ["SUBTRACT_RELAY_HOST"],
            str(IPv4Address(os.environ["SUBTRACT_RELAY_IPV4"])),
            tuple(filter(None, os.getenv("PRIVATE_CIDRS", "").split(","))),
        )


def annotations(item):
    return item["metadata"].get("annotations", {}) if item else {}


def hostname(item):
    return item["spec"]["template"]["spec"]["nodeSelector"][HOST]


def running(item):
    return bool(item and item["spec"].get("replicas", 1))


def ready(item, pods):
    if not running(item) or len(pods) != 1:
        return False
    pod = pods[0]
    return (
        not pod["metadata"].get("deletionTimestamp")
        and annotations(item).get(OPERATION) == annotations(pod).get(OPERATION)
        and any(
            condition["type"] == "Ready" and condition["status"] == "True"
            for condition in pod.get("status", {}).get("conditions", [])
        )
    )


class Reconciler:
    def __init__(self, kube, store, settings):
        self.kube = kube
        self.store = store
        self.settings = settings

    def pods(self, computer, component):
        labels = computer.labels(component)
        selector = ",".join(f"{key}={value}" for key, value in labels.items())
        namespace = resource.PLATFORM if component == "gateway" else computer.namespace
        return self.kube.list("Pod", namespace=namespace, selector=selector)

    def deploy(self, computer, component):
        namespace = resource.PLATFORM if component == "gateway" else computer.namespace
        item = self.kube.get("Deployment", computer.name, namespace)
        if item is not None:
            self.kube.check_owner(
                computer.resource("Deployment", platform=component == "gateway", component=component),
                item,
            )
        return item

    def reconcile(self, state):
        computer = resource.Computer(state["account_id"], state["id"])
        workspace = self.deploy(computer, "workspace")
        gateway = self.deploy(computer, "gateway")
        if state["desired_state"] == "stopped" or not state["accepting"]:
            self.stop(state, computer, workspace, gateway)
            return

        try:
            disk, volume = self.prepare(state, computer, workspace)
        except OwnershipError:
            if running(gateway):
                self.scale(state, gateway, 0)
            raise
        workspace_pods = self.pods(computer, "workspace")
        current_ready = ready(workspace, workspace_pods) and volume is not None
        gateway_ready = False
        if current_ready or running(gateway):
            gateway_ready = self.prepare_gateway(state, computer, gateway)
        self.converge_workspace(state, computer, workspace, disk, volume, current_ready, gateway_ready)

    def scale(self, state, deployment, count):
        self.store.expect(state)
        self.kube.update(deployment, {"spec": {"replicas": count}})

    def stop(self, state, computer, workspace, gateway):
        if running(gateway):
            self.scale(state, gateway, 0)
        if running(workspace) or any(
            annotations(workspace).get(key) for key in (ROLLBACK_SIZE, ROLLBACK_NODE)
        ):
            self.store.expect(state)
            self.kube.update(workspace, {
                "metadata": {"annotations": {ROLLBACK_SIZE: None, ROLLBACK_NODE: None}},
                "spec": {"replicas": 0},
            })
        pending = bool(self.pods(computer, "gateway") or self.pods(computer, "workspace"))
        self.store.report(
            state,
            "stopping" if pending else "stopped",
            detail=None if state["accepting"] else SHUTDOWN,
            gateway_applied=not pending,
        )

    def prepare(self, state, computer, workspace):
        self.store.expect(state)
        self.kube.ensure(resource.namespace(computer))
        wanted_class = resource.storage_class(computer)
        storage_class = self.kube.ensure(wanted_class)
        keys = ("provisioner", "parameters", "volumeBindingMode", "reclaimPolicy")
        if any(storage_class.get(key) != wanted_class[key] for key in keys):
            raise OwnershipError("Computer StorageClass no longer matches its definition")

        wanted = resource.disk(computer)
        existing = self.kube.get("PersistentVolumeClaim", computer.name, computer.namespace)
        volumes = [
            volume for volume in self.kube.list("PersistentVolume")
            if volume["spec"].get("storageClassName") == computer.storage_class
        ]
        if existing is None:
            if volumes or workspace is not None:
                raise OwnershipError("A previous disk exists for this Computer")
            existing = self.kube.create(wanted)
        self.kube.check_owner(wanted, existing)
        claim_uid = existing["metadata"]["uid"]
        if workspace and annotations(workspace).get(resource.DISK_UID) != claim_uid:
            raise OwnershipError("Computer disk claim was replaced")
        if (
            existing["spec"].get("storageClassName") != computer.storage_class
            or existing["spec"].get("accessModes") != ["ReadWriteOncePod"]
            or existing["spec"].get("volumeMode") != "Filesystem"
            or existing["spec"].get("resources", {}).get("requests", {}).get("storage") != "40Gi"
        ):
            raise OwnershipError("Computer disk no longer matches its definition")
        volume_name = existing["spec"].get("volumeName")
        for item in volumes:
            claim = item["spec"].get("claimRef", {})
            if (
                claim.get("uid") != claim_uid
                or claim.get("namespace") != computer.namespace
                or claim.get("name") != computer.name
                or item["spec"].get("csi", {}).get("driver") != resource.DRIVER
                or (volume_name and item["metadata"]["name"] != volume_name)
            ):
                raise OwnershipError("Computer disk is not the bound Auto Mode volume")
        if volume_name and len(volumes) != 1:
            raise OwnershipError("Computer disk is not present")

        self.kube.apply(resource.workspace_policy(computer, self.settings.private_cidrs))
        self.kube.apply(resource.workspace_service(computer))
        return existing, volumes[0] if volume_name else None

    def candidate(self, computer, size, disk, volume, *, nodes=None):
        details = disk["metadata"].get("annotations", {})
        selected = details.get("volume.kubernetes.io/selected-node")
        if nodes is None:
            nodes = self.kube.list("Node")
        if selected:
            prior = next((node for node in nodes if node["metadata"]["name"] == selected), None)
            zone = prior["metadata"].get("labels", {}).get(ZONE) if prior else None
        else:
            zone = None
        zones = allowed_zones(volume)
        runtime = self.kube.get("RuntimeClass", resource.RUNTIME)
        if runtime is None:
            raise ValueError("AWS Nitro RuntimeClass is unavailable")
        deploys = self.kube.list(
            "Deployment",
            selector=f"{resource.MANAGED}={resource.MANAGER},{resource.COMPONENT}=workspace",
        )
        return assign_node(
            nodes, self.kube.list("Pod"), deploys, runtime, computer, size,
            zone=zone if volume is None else None,
            allowed_zones=zones,
        )

    def start(self, state, computer, disk, size, node, *, rollback=None, failed=False):
        metadata = {
            SIZE: size,
            GENERATION: str(state["generation"]),
            OPERATION: uuid4().hex,
            DEADLINE: str(int(time.time()) + START_DEADLINE),
            FAILED: "true" if failed else "false",
            HEALTHY: "false",
            ROLLBACK_SIZE: rollback[0] if rollback else "",
            ROLLBACK_NODE: rollback[1] if rollback else "",
        }
        definition = attach_policy(resource.workspace(
            computer, self.settings.workspace_image, size, node, disk["metadata"]["uid"], metadata
        ))
        self.store.expect(state)
        return self.kube.apply(definition)

    def converge_workspace(self, state, computer, workspace, disk, volume, current_ready, gateway_ready):
        current = annotations(workspace)
        size = current.get(SIZE)
        desired = state["desired_size"]
        same_generation = current.get(GENERATION) == str(state["generation"])
        failed = same_generation and current.get(FAILED) == "true"

        if failed:
            if not running(workspace) and current.get(ROLLBACK_SIZE):
                self.restore_previous(state, computer, disk, volume, current[ROLLBACK_SIZE])
                return
            if current_ready:
                self.record_healthy(state, workspace, current)
            elif running(workspace) and self.resume_after_turnover(state, computer, workspace, disk, volume, current):
                return
            if not current_ready and running(workspace) and self.timed_out(current):
                self.scale(state, workspace, 0)
            self.store.report(
                state, "error",
                size=size if current_ready else None,
                detail="The requested size could not start. The previous size was restored."
                if current_ready else "The Computer could not start. Its disk was preserved.",
                gateway_applied=current_ready and gateway_ready,
            )
            return

        if not running(workspace) or size != desired:
            rollback = (current[ROLLBACK_SIZE], current[ROLLBACK_NODE]) if current.get(ROLLBACK_SIZE) else None
            if not running(workspace) and self.disk_in_use(computer, volume):
                self.store.report(
                    state, "resizing" if rollback else "starting",
                    detail="Waiting for the Computer disk to detach",
                )
                return
            node = self.candidate(computer, desired, disk, volume)
            if node is None:
                self.store.report(
                    state, "waiting_capacity", size=size if current_ready else None,
                    detail="No node in the disk’s zone has the required headroom"
                    if volume else "No node has the required headroom",
                    gateway_applied=gateway_ready,
                )
                return
            if running(workspace):
                was_healthy = current_ready or current.get(HEALTHY) == "true"
                if was_healthy:
                    rollback = (size, hostname(workspace))
                self.drain_for_resize(state, workspace, rollback)
                return
            self.start(state, computer, disk, desired, node, rollback=rollback)
            self.store.report(state, "resizing" if rollback else "starting", size=rollback[0] if rollback else None)
            return

        if current_ready:
            self.record_healthy(state, workspace, current)
            self.store.report(
                state, "running" if gateway_ready else "starting",
                size=size,
                detail=None if gateway_ready else "Starting the Mac gateway",
                gateway_applied=gateway_ready,
            )
            return

        if self.resume_after_turnover(state, computer, workspace, disk, volume, current):
            return
        if self.timed_out(current):
            self.recover(state, workspace, current)
            return
        self.store.report(
            state, "resizing" if current.get(ROLLBACK_SIZE) else "starting",
            size=current.get(ROLLBACK_SIZE) or None,
        )

    def disk_in_use(self, computer, volume):
        if self.pods(computer, "workspace"):
            return True
        if volume is None:
            return False
        name = volume["metadata"]["name"]
        return any(item["spec"]["source"].get("persistentVolumeName") == name
                   for item in self.kube.list("VolumeAttachment"))

    def drain_for_resize(self, state, workspace, rollback, *, failed=False):
        self.store.expect(state)
        self.kube.update(workspace, {
            "metadata": {"annotations": {
                ROLLBACK_SIZE: rollback[0] if rollback else None,
                ROLLBACK_NODE: rollback[1] if rollback else None,
                FAILED: "true" if failed else "false",
                GENERATION: str(state["generation"]),
            }},
            "spec": {"replicas": 0},
        })
        self.store.report(state, "resizing", detail="Waiting for the Computer disk to detach")

    @staticmethod
    def timed_out(current):
        deadline = current.get(DEADLINE)
        return bool(deadline and time.time() > int(deadline))

    def record_healthy(self, state, workspace, current):
        if current.get(HEALTHY) != "true" or current.get(DEADLINE):
            self.store.expect(state)
            self.kube.update(workspace, {"metadata": {"annotations": {
                HEALTHY: "true", DEADLINE: None, ROLLBACK_SIZE: None, ROLLBACK_NODE: None,
            }}})

    def resume_after_turnover(self, state, computer, workspace, disk, volume, current):
        if current.get(HEALTHY) != "true":
            return False
        nodes = self.kube.list("Node")
        if not any(
            item["metadata"].get("labels", {}).get(HOST) == hostname(workspace) and node_ready(item)
            for item in nodes
        ):
            node = self.candidate(computer, current[SIZE], disk, volume, nodes=nodes)
            if node is None:
                self.store.report(state, "waiting_capacity", detail="Waiting for a replacement node in the disk’s zone")
            else:
                self.start(state, computer, disk, current[SIZE], node, failed=current.get(FAILED) == "true")
                self.store.report(state, "starting", detail="Restarting the Computer on a replacement node")
            return True
        if not current.get(DEADLINE):
            self.store.expect(state)
            self.kube.update(workspace, {"metadata": {"annotations": {
                DEADLINE: str(int(time.time()) + START_DEADLINE),
            }}})
            self.store.report(state, "starting", size=current[SIZE], detail="Restarting the Computer")
            return True
        return False

    def restore_previous(self, state, computer, disk, volume, size):
        if self.disk_in_use(computer, volume):
            self.store.report(state, "resizing", detail="Waiting for the Computer disk to detach")
            return
        node = self.candidate(computer, size, disk, volume)
        if node is None:
            self.store.report(state, "waiting_capacity", detail="Waiting for capacity to restore the previous size")
            return
        self.start(state, computer, disk, size, node, failed=True)
        self.store.report(state, "resizing", detail="Restoring the previous size")

    def recover(self, state, workspace, current):
        old_size = current.get(ROLLBACK_SIZE)
        if old_size:
            self.drain_for_resize(state, workspace, (old_size, current[ROLLBACK_NODE]), failed=True)
            return
        self.store.expect(state)
        self.kube.update(workspace, {
            "metadata": {"annotations": {FAILED: "true", GENERATION: str(state["generation"])}},
            "spec": {"replicas": 0},
        })
        self.store.report(state, "error", detail="The Computer could not start. Its disk was preserved.")

    def prepare_gateway(self, state, computer, item):
        self.store.expect(state)
        revision = state["connection_revision"]
        self.kube.apply(resource.gateway_policy(computer, self.settings.relay_ipv4, self.settings.private_cidrs))
        key = gateway_identity(self.kube, computer, self.settings.relay_host, state["allowed_keys"])
        self.store.publish_gateway(state, key["address"], key["public_key"])
        if not running(item) or annotations(item).get(OPERATION) != str(revision):
            self.store.expect(state)
            item = self.kube.apply(resource.gateway(
                computer, self.settings.gateway_image, self.settings.relay_host, revision
            ))
        return ready(item, self.pods(computer, "gateway"))


def allowed_zones(volume):
    if not volume:
        return None
    terms = volume["spec"].get("nodeAffinity", {}).get("required", {}).get("nodeSelectorTerms", [])
    zone_keys = (ZONE, "topology.ebs.csi.aws.com/zone", "topology.ebs.csi.eks.amazonaws.com/zone")
    zones = {
        value for term in terms for match in term.get("matchExpressions", [])
        if match["operator"] == "In" and match["key"] in zone_keys
        for value in match["values"]
    }
    if not zones:
        raise OwnershipError("Bound Computer disk has no verifiable availability zone")
    return zones


def gateway_identity(kube, computer, relay_host, allowed_keys):
    if any(not NODE_KEY.fullmatch(key) for key in allowed_keys):
        raise ValueError("A Mac public key is invalid")
    wanted = computer.resource("Secret", platform=True, component="gateway")
    existing = kube.get("Secret", computer.name, resource.PLATFORM)
    if existing is None:
        result = subprocess.run(
            [KEYGEN, "keygen", "--region=" + relay_host],
            capture_output=True, check=True, timeout=10,
        )
        generated = json.loads(result.stdout)
        wanted["stringData"] = {
            "server.private.json": json.dumps(generated["server_key"]),
            "address": generated["address"],
            "public-key": generated["public_key"],
            "allowlist": allowed_keys_file(allowed_keys),
        }
        existing = kube.create(wanted)
    kube.check_owner(wanted, existing)
    data = existing["data"]
    keys_file = allowed_keys_file(allowed_keys)
    if b64decode(data.get("allowlist", "")).decode() != keys_file:
        kube.update(existing, {"stringData": {"allowlist": keys_file}})
    return {
        "address": b64decode(data["address"]).decode(),
        "public_key": b64decode(data["public-key"]).decode(),
    }


def allowed_keys_file(allowed_keys):
    return "".join(f"{key}\n" for key in allowed_keys)
