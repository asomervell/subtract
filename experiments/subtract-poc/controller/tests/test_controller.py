"""Lifecycle tests using the controller's Kubernetes and Postgres boundaries."""

from base64 import b64encode
from copy import deepcopy
from unittest import TestCase
from unittest.mock import patch
from uuid import UUID

from poc_controller import resources as resource
from poc_controller.capacity import assign_node, pod_request, request
from poc_controller.kube import Kube, OwnershipError
from poc_controller.reconcile import (
    DEADLINE, FAILED, HEALTHY, OPERATION, Reconciler, Settings, allowed_zones, annotations,
)
from poc_controller.store import StaleState


COMPUTER = resource.Computer(UUID(int=1), UUID(int=2))
OTHER = resource.Computer(UUID(int=3), UUID(int=4))
IMAGE = "ecr.example.test/subtract@sha256:" + "a" * 64
RUNTIME = {
    "overhead": {"podFixed": {"memory": "256Mi", resource.SANDBOX_SLOT: "1"}},
    "scheduling": {"nodeSelector": {"eks.amazonaws.com/compute-type": "auto"}},
}


def node(name="node-a", *, cpu="8", memory="24Gi", zone="us-west-1a", slots="4"):
    return {
        "metadata": {
            "name": name,
            "labels": {
                "kubernetes.io/hostname": name,
                resource.POOL: "sandbox",
                "topology.kubernetes.io/zone": zone,
                "eks.amazonaws.com/compute-type": "auto",
            },
        },
        "status": {
            "allocatable": {"cpu": cpu, "memory": memory, resource.SANDBOX_SLOT: slots},
            "conditions": [{"type": "Ready", "status": "True"}],
        },
    }


def volume(computer, uid):
    return {
        "kind": "PersistentVolume",
        "metadata": {"name": "pv-" + computer.name},
        "spec": {
            "storageClassName": computer.storage_class,
            "claimRef": {"uid": uid, "namespace": computer.namespace, "name": computer.name},
            "csi": {"driver": resource.DRIVER},
            "nodeAffinity": {"required": {"nodeSelectorTerms": [{"matchExpressions": [{
                "operator": "In", "key": "topology.ebs.csi.eks.amazonaws.com/zone", "values": ["us-west-1a"],
            }]}]}},
        },
    }


class MemoryKube:
    check_owner = staticmethod(Kube.check_owner)

    def __init__(self):
        self.items = {}
        self.create({"kind": "RuntimeClass", "metadata": {"name": resource.RUNTIME}, **RUNTIME})
        self.create({"kind": "Node", **node()})

    def get(self, kind, name, namespace=None):
        return self.items.get((kind, namespace, name))

    def list(self, kind, *, namespace=None, selector=None):
        expected = dict(part.split("=") for part in selector.split(",")) if selector else {}
        return [
            value for (actual_kind, actual_namespace, _), value in self.items.items()
            if kind == actual_kind and (namespace is None or namespace == actual_namespace)
            and all(value["metadata"].get("labels", {}).get(key) == val for key, val in expected.items())
        ]

    def create(self, body):
        result = deepcopy(body)
        meta = result["metadata"]
        meta["uid"] = f"test-{len(self.items)}"
        key = (result["kind"], meta.get("namespace"), meta["name"])
        self.items[key] = result
        return result

    def ensure(self, body):
        meta = body["metadata"]
        current = self.get(body["kind"], meta["name"], meta.get("namespace"))
        return self.check_owner(body, current) if current else self.create(body)

    def apply(self, body):
        meta = body["metadata"]
        current = self.get(body["kind"], meta["name"], meta.get("namespace"))
        if current:
            self.check_owner(body, current)
        return self.create(body)

    def update(self, current, changes):
        def merge(old, replacement):
            return {
                **{key: value for key, value in old.items() if key not in replacement},
                **{
                    key: merge(old.get(key, {}), val) if isinstance(val, dict) else val
                    for key, val in replacement.items() if val is not None
                },
            }
        result = merge(current, changes)
        meta = result["metadata"]
        self.items[(result["kind"], meta.get("namespace"), meta["name"])] = result
        return result

    def bind(self, computer):
        claim = self.get("PersistentVolumeClaim", computer.name, computer.namespace)
        item = self.create(volume(computer, claim["metadata"]["uid"]))
        self.update(claim, {"spec": {"volumeName": item["metadata"]["name"]}})
        return self.get("PersistentVolumeClaim", computer.name, computer.namespace)

    def make_ready(self, deployment):
        meta = deployment["metadata"]
        template = deployment["spec"]["template"]
        return self.create({
            "kind": "Pod",
            "metadata": {
                "name": meta["name"] + "-pod",
                "namespace": meta["namespace"],
                **template["metadata"],
            },
            "spec": template["spec"],
            "status": {"conditions": [{"type": "Ready", "status": "True"}]},
        })


class MemoryStore:
    def __init__(self):
        self.status = None
        self.identity = None
        self.stale = False

    def expect(self, _state):
        if self.stale:
            raise StaleState

    def report(self, _state, status, **details):
        self.status = (status, details)

    def publish_gateway(self, _state, address, key):
        self.identity = (address, key)


def state(computer=COMPUTER, **changes):
    return {
        "id": computer.computer_id,
        "account_id": computer.account_id,
        "accepting": True,
        "desired_state": "running",
        "desired_size": "small",
        "generation": 1,
        "connection_revision": 0,
        "allowed_keys": [],
        **changes,
    }


class CapacityTests(TestCase):
    def test_large_requires_real_headroom_and_disk_zone(self):
        low_memory = node(memory="20Gi")
        other_zone = node("node-b", zone="us-west-1b")
        zones = allowed_zones(volume(COMPUTER, "uid"))
        self.assertIsNone(assign_node([low_memory, other_zone], [], [], RUNTIME, COMPUTER, "large",
                                      allowed_zones=zones))
        self.assertEqual("node-b", assign_node([low_memory, other_zone], [], [], RUNTIME, COMPUTER, "large"))

    def test_existing_pods_and_unbound_reservations_are_counted(self):
        workspace = resource.workspace(
            OTHER, IMAGE, "small", "node-a", "test-claim",
            {OPERATION: "1-apply", resource.ANNOTATION + "size": "small"},
        )
        self.assertIsNone(assign_node([node(slots="1")], [], [workspace], RUNTIME, COMPUTER, "small"))
        self.assertEqual("node-a", assign_node([node(slots="1")], [], [workspace], RUNTIME, OTHER, "large"))
        pod = {
            "metadata": {"name": "occupied", "namespace": "another"},
            "spec": {"nodeName": "node-a", "containers": [{
                "resources": {"requests": {"cpu": "3", "memory": "8Gi"}},
            }]},
        }
        self.assertIsNone(assign_node([node()], [pod], [], RUNTIME, COMPUTER, "large"))

    def test_init_peak_and_pod_limits_count_overhead(self):
        pod = {
            "spec": {
                "containers": [{"resources": {"requests": {"cpu": "500m", "memory": "512Mi"}}}],
                "initContainers": [
                    {"restartPolicy": "Always", "resources": {"requests": {"cpu": "500m"}}},
                    {"resources": {"requests": {"cpu": "1"}}},
                ],
                "resources": {"requests": {"memory": "2Gi"}},
                "overhead": RUNTIME["overhead"]["podFixed"],
            },
        }
        self.assertEqual(pod_request(pod), request({
            "cpu": "1500m", "memory": "2304Mi", resource.SANDBOX_SLOT: "1",
        }))


class LifecycleTests(TestCase):
    def setUp(self):
        policy = patch("poc_controller.reconcile.attach_policy", side_effect=lambda definition: definition)
        policy.start()
        self.addCleanup(policy.stop)
        self.kube = MemoryKube()
        self.store = MemoryStore()
        self.controller = Reconciler(
            self.kube, self.store, Settings(IMAGE, IMAGE, "relay.example.test", "18.1.2.3", ()),
        )
        identity = COMPUTER.resource("Secret", platform=True, component="gateway")
        identity["data"] = {
            name: b64encode(value.encode()).decode()
            for name, value in {"address": "test-address", "public-key": "nodekey:" + "e" * 64}.items()
        }
        self.kube.create(identity)

    def workspace(self):
        return self.kube.get("Deployment", COMPUTER.name, COMPUTER.namespace)

    def gateway(self):
        return self.kube.get("Deployment", COMPUTER.name, resource.PLATFORM)

    def reconcile_running(self):
        self.controller.reconcile(state())
        self.assertEqual("starting", self.store.status[0])
        self.kube.bind(COMPUTER)
        self.kube.make_ready(self.workspace())
        self.controller.reconcile(state())
        self.assertEqual("starting", self.store.status[0])
        self.kube.make_ready(self.gateway())
        self.controller.reconcile(state())
        self.assertEqual(("running", {"size": "small", "detail": None, "gateway_applied": True}), self.store.status)

    def test_isolated_start_stop_preserves_disk_and_waits_for_old_pods(self):
        self.reconcile_running()
        claim = self.kube.get("PersistentVolumeClaim", COMPUTER.name, COMPUTER.namespace)
        self.controller.reconcile(state(generation=2, accepting=False))
        self.assertEqual("stopping", self.store.status[0])
        self.assertEqual(0, self.workspace()["spec"]["replicas"])
        self.assertEqual(0, self.gateway()["spec"]["replicas"])
        for pod in self.kube.list("Pod"):
            meta = pod["metadata"]
            del self.kube.items[("Pod", meta["namespace"], meta["name"])]
        self.controller.reconcile(state(generation=2, accepting=False))
        self.assertEqual("stopped", self.store.status[0])
        self.assertEqual(claim, self.kube.get("PersistentVolumeClaim", COMPUTER.name, COMPUTER.namespace))

    def test_pending_workspace_reports_null_size_when_no_rollback_is_available(self):
        self.controller.reconcile(state())
        self.kube.bind(COMPUTER)
        self.controller.reconcile(state())
        self.assertEqual(("starting", {"size": None}), self.store.status)

    def test_resize_does_not_stop_old_workspace_when_headroom_is_unavailable(self):
        self.reconcile_running()
        self.kube.items[("Node", None, "node-a")] = node(memory="20Gi")
        old = self.workspace()
        self.controller.reconcile(state(generation=2, desired_size="large"))
        self.assertEqual("waiting_capacity", self.store.status[0])
        self.assertEqual("small", self.store.status[1]["size"])
        self.assertEqual(old, self.workspace())

    def test_failed_recreate_returns_to_original_size(self):
        self.reconcile_running()
        claim = self.kube.get("PersistentVolumeClaim", COMPUTER.name, COMPUTER.namespace)
        self.controller.reconcile(state(generation=2, desired_size="large"))
        self.assertEqual("resizing", self.store.status[0])
        self.assertEqual(0, self.workspace()["spec"]["replicas"])
        attachment = self.kube.create({
            "kind": "VolumeAttachment",
            "metadata": {"name": "test-attachment"},
            "spec": {"source": {"persistentVolumeName": claim["spec"]["volumeName"]}},
        })
        del self.kube.items["Pod", COMPUTER.namespace, COMPUTER.name + "-pod"]
        self.controller.reconcile(state(generation=2, desired_size="large"))
        self.assertEqual(0, self.workspace()["spec"]["replicas"])
        self.assertEqual("Waiting for the Computer disk to detach", self.store.status[1]["detail"])
        del self.kube.items["VolumeAttachment", None, attachment["metadata"]["name"]]
        self.controller.reconcile(state(generation=2, desired_size="large"))
        self.assertEqual(1, self.workspace()["spec"]["replicas"])
        self.kube.update(self.workspace(), {"metadata": {"annotations": {DEADLINE: "1"}}})
        self.controller.reconcile(state(generation=2, desired_size="large"))
        self.assertEqual(0, self.workspace()["spec"]["replicas"])
        self.controller.reconcile(state(generation=2, desired_size="large"))
        old_workspace = self.workspace()
        self.assertEqual("true", annotations(old_workspace)[FAILED])
        self.assertEqual("small", annotations(old_workspace)[resource.ANNOTATION + "size"])
        self.assertEqual(claim["metadata"]["uid"], annotations(old_workspace)[resource.DISK_UID])
        self.kube.make_ready(old_workspace)
        self.controller.reconcile(state(generation=2, desired_size="large"))
        self.assertEqual("error", self.store.status[0])
        self.assertEqual("small", self.store.status[1]["size"])

    def test_revoke_requires_ready_new_gateway_generation(self):
        self.reconcile_running()
        self.controller.reconcile(state(connection_revision=1))
        self.assertEqual("1", annotations(self.gateway())[OPERATION])
        self.assertFalse(self.store.status[1]["gateway_applied"])
        self.kube.make_ready(self.gateway())
        self.controller.reconcile(state(connection_revision=1))
        self.assertTrue(self.store.status[1]["gateway_applied"])

    def test_previously_healthy_workspace_gets_fresh_deadline_after_transient_loss(self):
        self.reconcile_running()
        current = self.workspace()
        self.assertEqual("true", annotations(current)[HEALTHY])
        self.assertNotIn(DEADLINE, annotations(current))
        del self.kube.items["Pod", COMPUTER.namespace, COMPUTER.name + "-pod"]
        self.controller.reconcile(state())
        self.assertEqual("starting", self.store.status[0])
        waiting = self.workspace()
        self.assertIn(DEADLINE, annotations(waiting))
        self.assertEqual(annotations(current)[OPERATION], annotations(waiting)[OPERATION])
        self.kube.make_ready(waiting)
        self.controller.reconcile(state())
        self.assertEqual("running", self.store.status[0])
        self.assertNotIn(DEADLINE, annotations(self.workspace()))

    def test_node_turnover_waits_for_same_zone_then_uses_a_new_pod_operation(self):
        self.reconcile_running()
        current = self.workspace()
        claim_uid = annotations(current)[resource.DISK_UID]
        del self.kube.items["Pod", COMPUTER.namespace, COMPUTER.name + "-pod"]
        del self.kube.items["Node", None, "node-a"]
        self.kube.create({"kind": "Node", **node("node-b", zone="us-west-1b")})
        self.controller.reconcile(state())
        self.assertEqual("waiting_capacity", self.store.status[0])
        self.assertEqual(current, self.workspace())
        self.kube.create({"kind": "Node", **node("node-a-replacement")})
        self.controller.reconcile(state())
        recreated = self.workspace()
        self.assertEqual("starting", self.store.status[0])
        self.assertEqual("node-a-replacement", recreated["spec"]["template"]["spec"]["nodeSelector"]["kubernetes.io/hostname"])
        self.assertNotEqual(annotations(current)[OPERATION], annotations(recreated)[OPERATION])
        self.assertEqual(claim_uid, annotations(recreated)[resource.DISK_UID])
        self.kube.make_ready(recreated)
        self.controller.reconcile(state())
        self.assertEqual("running", self.store.status[0])

    def test_replaced_disk_disconnects_gateway(self):
        self.reconcile_running()
        claim = self.kube.get("PersistentVolumeClaim", COMPUTER.name, COMPUTER.namespace)
        self.kube.update(claim, {"metadata": {"uid": "foreign-id"}})
        with self.assertRaises(OwnershipError):
            self.controller.reconcile(state())
        self.assertEqual(0, self.gateway()["spec"]["replicas"])

    def test_stale_generation_cannot_allocate(self):
        self.store.stale = True
        with self.assertRaises(StaleState):
            self.controller.reconcile(state())
        self.assertIsNone(self.workspace())


class ResourceTests(TestCase):
    def test_privileged_daemon_is_guest_only_with_a_unix_socket(self):
        item = resource.workspace(COMPUTER, IMAGE, "small", "node-a", "claim-uid", {OPERATION: "1"})
        pod = item["spec"]["template"]["spec"]
        desktop, daemon = pod["containers"]
        self.assertEqual(resource.RUNTIME, pod["runtimeClassName"])
        self.assertFalse(pod["automountServiceAccountToken"])
        self.assertFalse(any("hostPath" in volume or "secret" in volume for volume in pod["volumes"]))
        self.assertNotIn("privileged", desktop["securityContext"])
        self.assertTrue(daemon["securityContext"]["privileged"])
        self.assertNotIn("ports", daemon)
        self.assertIn("--host=unix://" + resource.DEV_SOCKET, daemon["args"])
        self.assertEqual(["ReadWriteOncePod"], resource.disk(COMPUTER)["spec"]["accessModes"])
        self.assertTrue(resource.storage_class(COMPUTER)["parameters"]["encrypted"] == "true")

    def test_gateway_and_tenant_policy_do_not_authorize_other_computers(self):
        gateway = resource.gateway_policy(COMPUTER, "18.1.2.3", ("10.90.0.0/16",))
        desktop = resource.workspace_policy(COMPUTER, ("10.90.0.0/16",))
        from_peer = desktop["spec"]["ingress"][0]["from"][0]
        to_peer = gateway["spec"]["egress"][1]["to"][0]
        self.assertEqual(COMPUTER.labels("gateway"), from_peer["podSelector"]["matchLabels"])
        self.assertEqual(COMPUTER.labels("workspace"), to_peer["podSelector"]["matchLabels"])
        excluded = desktop["spec"]["egress"][1]["to"][0]["ipBlock"]["except"]
        self.assertIn("169.254.0.0/16", excluded)
        self.assertIn("10.90.0.0/16", excluded)
        self.assertEqual([], gateway["spec"]["ingress"])

    def test_gateway_image_reference_must_be_pinned(self):
        with self.assertRaises(ValueError):
            resource.gateway(COMPUTER, "example/gateway:latest", "relay.example.test", 1)
