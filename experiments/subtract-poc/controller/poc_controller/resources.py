"""Kubernetes resource definitions for the trusted controller."""

from dataclasses import dataclass
from ipaddress import IPv4Network
import re
from uuid import UUID


PLATFORM = "subtract-platform"
RUNTIME = "isolated-sandbox"
POOL = "subtractos.com/pool"
OWNER = "subtractos.com/account"
COMPUTER = "subtractos.com/computer"
COMPONENT = "app.kubernetes.io/component"
MANAGED = "app.kubernetes.io/managed-by"
MANAGER = "subtract-poc"
DISK_UID = "subtractos.com/disk-uid"
SANDBOX_SLOT = "eks.amazonaws.com/nitro-sandbox"
ANNOTATION = "subtractos.com/"
DRIVER = "ebs.csi.eks.amazonaws.com"
DOCKER_IMAGE = (
    "public.ecr.aws/docker/library/docker:29.9.2-dind"
    "@sha256:9e79b879b177fbd72c34376a3dd3d91747da5db49e1f560f76aea59561471977"
)
SOCKET_DIR = "/run/subtract-docker"
DEV_SOCKET = f"{SOCKET_DIR}/docker.sock"
# Nitro boots with unprivileged user namespaces disabled. Chromium uses them
# for its renderer sandbox. This setting is local to the Computer's guest.
GUEST_SETUP = "echo 128 > /proc/sys/user/max_user_namespaces"
PUBLIC_IPV4_EXCLUSIONS = (
    "0.0.0.0/8",
    "10.0.0.0/8",
    "100.64.0.0/10",
    "127.0.0.0/8",
    "169.254.0.0/16",
    "172.16.0.0/12",
    "192.0.0.0/24",
    "192.168.0.0/16",
    "198.18.0.0/15",
    "224.0.0.0/4",
    "240.0.0.0/4",
)

# The per-container requests divide the guaranteed amount; the whole running
# sandbox shares the selected capacity under the Kubernetes 1.36 pod limit.
SIZES = {
    "small": ("1", "2Gi", "750m", "1536Mi", "250m", "512Mi"),
    "large": ("4", "16Gi", "3", "12Gi", "1", "4Gi"),
}


@dataclass(frozen=True)
class Computer:
    account_id: UUID
    computer_id: UUID

    @property
    def namespace(self):
        return f"acct-{self.account_id.hex}"

    @property
    def name(self):
        return f"member-{self.computer_id.hex}"

    @property
    def storage_class(self):
        return f"subtract-gp3-{self.name}"

    def labels(self, component):
        return {
            MANAGED: MANAGER,
            OWNER: self.namespace,
            COMPUTER: self.name,
            COMPONENT: component,
        }

    def resource(self, kind, api_version="v1", *, platform=False, name=None, component="workspace", **body):
        return {
            "apiVersion": api_version,
            "kind": kind,
            "metadata": {
                "name": name or self.name,
                "namespace": PLATFORM if platform else self.namespace,
                "labels": self.labels(component),
            },
            **body,
        }


def pinned_image(value):
    if not re.fullmatch(
        r"[a-zA-Z0-9][a-zA-Z0-9._:/-]+@sha256:[0-9a-f]{64}", value
    ):
        raise ValueError("Workload images require SHA-256 digests")
    return value


def namespace(computer):
    return {
        "apiVersion": "v1",
        "kind": "Namespace",
        "metadata": {
            "name": computer.namespace,
            "labels": {MANAGED: MANAGER, OWNER: computer.namespace},
        },
    }


def disk(computer):
    return computer.resource(
        "PersistentVolumeClaim",
        spec={
            "accessModes": ["ReadWriteOncePod"],
            "volumeMode": "Filesystem",
            "storageClassName": computer.storage_class,
            "resources": {"requests": {"storage": "40Gi"}},
        },
    )


def storage_class(computer):
    return {
        "apiVersion": "storage.k8s.io/v1",
        "kind": "StorageClass",
        "metadata": {
            "name": computer.storage_class,
            "labels": computer.labels("workspace"),
        },
        "provisioner": DRIVER,
        "parameters": {
            "encrypted": "true",
            "type": "gp3",
            "tagSpecification_1": "Project=subtract-poc",
        },
        "volumeBindingMode": "WaitForFirstConsumer",
        "reclaimPolicy": "Retain",
    }


def workspace_service(computer):
    return computer.resource(
        "Service",
        spec={
            "type": "ClusterIP",
            "selector": computer.labels("workspace"),
            "ports": [{"name": "desktop", "port": 8080, "targetPort": "desktop"}],
        },
    )


def toleration(pool):
    return [{"key": POOL, "operator": "Equal", "value": pool, "effect": "NoSchedule"}]


def resources(cpu, memory):
    return {"cpu": cpu, "memory": memory}


def probe(command, period=5, failures=30):
    return {
        "exec": {"command": command},
        "periodSeconds": period,
        "timeoutSeconds": 3,
        "failureThreshold": failures,
    }


def deployment(computer, component, annotations, pod_spec, running=True):
    labels = computer.labels(component)
    item = computer.resource(
        "Deployment",
        "apps/v1",
        platform=component == "gateway",
        component=component,
        spec={
            "replicas": int(running),
            "strategy": {"type": "Recreate"},
            "progressDeadlineSeconds": 600,
            "selector": {"matchLabels": labels},
            "template": {"metadata": {"labels": labels}, "spec": pod_spec},
        },
    )
    item["metadata"]["annotations"] = annotations
    # The operation identifier is used to count reservations until the precise
    # pod from this template is bound. Other annotations are controller state.
    item["spec"]["template"]["metadata"]["annotations"] = {
        ANNOTATION + "operation": annotations[ANNOTATION + "operation"]
    }
    return item


def workspace(computer, image, size, node, disk_uid, annotations, running=True):
    cpu, memory, desktop_cpu, desktop_memory, docker_cpu, docker_memory = SIZES[size]
    docker_check = ["docker", "--host", "unix://" + DEV_SOCKET, "info"]
    empty_dirs = ["socket", "docker-run", "docker-config", "tools"]
    pod = {
        "runtimeClassName": RUNTIME,
        "automountServiceAccountToken": False,
        "nodeSelector": {POOL: "sandbox", "kubernetes.io/hostname": node},
        "tolerations": toleration("sandbox"),
        "terminationGracePeriodSeconds": 20,
        "resources": {"requests": resources(cpu, memory), "limits": resources(cpu, memory)},
        "volumes": [
            {"name": "disk", "persistentVolumeClaim": {"claimName": computer.name}},
            {"name": "shared-memory", "emptyDir": {"medium": "Memory", "sizeLimit": "256Mi"}},
            *[{"name": name, "emptyDir": {}} for name in empty_dirs],
        ],
        "initContainers": [{
            "name": "configure-guest",
            "image": DOCKER_IMAGE,
            "command": ["/bin/sh", "-ec"],
            "args": [GUEST_SETUP],
            "resources": {"requests": resources("50m", "32Mi")},
            "securityContext": {"privileged": True, "readOnlyRootFilesystem": True},
        }, {
            "name": "initialize-computer",
            "image": DOCKER_IMAGE,
            "command": ["/bin/sh", "-euc"],
            "args": [
                "mkdir -p /data/desktop /data/docker /tools/cli-plugins; "
                "test ! -L /data/desktop; test ! -L /data/docker; "
                "chown 10001:10001 /data/desktop; chmod 0700 /data/desktop; "
                "cp /usr/local/bin/docker /tools/docker; "
                "cp /usr/local/libexec/docker/cli-plugins/docker-buildx /tools/cli-plugins/"
            ],
            "resources": {"requests": resources("50m", "32Mi")},
            "securityContext": {
                "runAsUser": 0,
                "allowPrivilegeEscalation": False,
                "capabilities": {"drop": ["ALL"], "add": ["CHOWN", "DAC_OVERRIDE", "FOWNER"]},
            },
            "volumeMounts": [
                {"name": "disk", "mountPath": "/data"},
                {"name": "tools", "mountPath": "/tools"},
            ],
        }],
        "containers": [{
            "name": "desktop",
            "image": pinned_image(image),
            "env": [
                {"name": "HOME", "value": "/workspace"},
                {"name": "SUBTRACT_COSMIC_MODE", "value": "native"},
                {"name": "SUBTRACT_LINUX_BROWSER", "value": "1"},
                {"name": "XDG_DATA_HOME", "value": "/workspace/.local/share"},
                {"name": "XDG_STATE_HOME", "value": "/workspace/.local/state"},
                {"name": "DOCKER_HOST", "value": "unix://" + DEV_SOCKET},
                {"name": "PATH", "value": "/opt/subtract-docker:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"},
            ],
            "ports": [{"name": "desktop", "containerPort": 8080}],
            "resources": {"requests": resources(desktop_cpu, desktop_memory)},
            "securityContext": {
                "runAsNonRoot": True,
                "runAsUser": 10001,
                "runAsGroup": 10001,
                "allowPrivilegeEscalation": False,
                "capabilities": {"drop": ["ALL"]},
            },
            "startupProbe": probe(["/usr/local/bin/subtract-cosmic-health"]),
            "readinessProbe": probe(["/usr/local/bin/subtract-cosmic-health"], failures=3),
            "volumeMounts": [
                {"name": "disk", "mountPath": "/workspace", "subPath": "desktop"},
                {"name": "shared-memory", "mountPath": "/dev/shm"},
                {"name": "socket", "mountPath": SOCKET_DIR, "readOnly": True},
                {"name": "tools", "mountPath": "/opt/subtract-docker", "readOnly": True},
                {
                    "name": "tools",
                    "mountPath": "/usr/local/libexec/docker/cli-plugins",
                    "subPath": "cli-plugins",
                    "readOnly": True,
                },
            ],
        }, {
            "name": "docker",
            "image": DOCKER_IMAGE,
            "args": ["dockerd", "--host=unix://" + DEV_SOCKET, "--group=10001"],
            "resources": {"requests": resources(docker_cpu, docker_memory)},
            "securityContext": {"privileged": True, "readOnlyRootFilesystem": True},
            "startupProbe": probe(docker_check),
            "readinessProbe": probe(docker_check, failures=3),
            "livenessProbe": probe(docker_check, failures=3),
            "volumeMounts": [
                {"name": "disk", "mountPath": "/var/lib/docker", "subPath": "docker"},
                {"name": "disk", "mountPath": "/workspace", "subPath": "desktop"},
                {"name": "socket", "mountPath": SOCKET_DIR},
                {"name": "docker-run", "mountPath": "/run"},
                {"name": "docker-config", "mountPath": "/root/.docker"},
            ],
        }],
    }
    return deployment(
        computer,
        "workspace",
        {**annotations, DISK_UID: disk_uid},
        pod,
        running,
    )


def gateway(computer, image, relay_host, revision, running=True):
    pod = {
        "automountServiceAccountToken": False,
        "nodeSelector": {POOL: "platform"},
        "tolerations": toleration("platform"),
        "terminationGracePeriodSeconds": 5,
        "securityContext": {"fsGroup": 65532},
        "volumes": [{
            "name": "key",
            "secret": {"secretName": computer.name, "defaultMode": 0o440},
        }],
        "containers": [{
            "name": "gateway",
            "image": pinned_image(image),
            "env": [
                {
                    "name": "SUBTRACT_WORKSPACE_ENDPOINT",
                    "value": f"{computer.name}.{computer.namespace}.svc.cluster.local:8080",
                },
                {"name": "SUBTRACT_RELAY_HOST", "value": relay_host},
            ],
            "resources": {"requests": resources("100m", "128Mi"), "limits": resources("1", "512Mi")},
            "securityContext": {
                "runAsNonRoot": True,
                "runAsUser": 65532,
                "runAsGroup": 65532,
                "allowPrivilegeEscalation": False,
                "readOnlyRootFilesystem": True,
                "capabilities": {"drop": ["ALL"]},
                "seccompProfile": {"type": "RuntimeDefault"},
            },
            "readinessProbe": probe(["/usr/local/bin/poc-gateway", "health"], failures=3),
            "volumeMounts": [{"name": "key", "mountPath": "/etc/subtract-gateway", "readOnly": True}],
        }],
    }
    return deployment(
        computer,
        "gateway",
        {ANNOTATION + "operation": str(revision)},
        pod,
        running,
    )


def dns_rule():
    return {
        "to": [{
            "namespaceSelector": {"matchLabels": {"kubernetes.io/metadata.name": "kube-system"}},
            "podSelector": {"matchLabels": {"k8s-app": "kube-dns"}},
        }],
        "ports": [{"protocol": protocol, "port": 53} for protocol in ("TCP", "UDP")],
    }


def peer(namespace_name, labels):
    return {
        "namespaceSelector": {"matchLabels": {"kubernetes.io/metadata.name": namespace_name}},
        "podSelector": {"matchLabels": labels},
    }


def workspace_policy(computer, private_cidrs):
    exclusions = sorted({*PUBLIC_IPV4_EXCLUSIONS, *(str(IPv4Network(cidr)) for cidr in private_cidrs)})
    return computer.resource(
        "NetworkPolicy",
        "networking.k8s.io/v1",
        spec={
            "podSelector": {"matchLabels": computer.labels("workspace")},
            "policyTypes": ["Ingress", "Egress"],
            "ingress": [{
                "from": [peer(PLATFORM, computer.labels("gateway"))],
                "ports": [{"protocol": "TCP", "port": 8080}],
            }],
            "egress": [
                dns_rule(),
                {
                    "to": [{"ipBlock": {"cidr": "0.0.0.0/0", "except": exclusions}}],
                    "ports": [{"protocol": "TCP", "port": port} for port in (80, 443)],
                },
            ],
        },
    )


def gateway_policy(computer, relay_ip, private_cidrs):
    exclusions = sorted({*PUBLIC_IPV4_EXCLUSIONS, *(str(IPv4Network(cidr)) for cidr in private_cidrs)})
    return computer.resource(
        "NetworkPolicy",
        "networking.k8s.io/v1",
        platform=True,
        component="gateway",
        spec={
            "podSelector": {"matchLabels": computer.labels("gateway")},
            "policyTypes": ["Ingress", "Egress"],
            "ingress": [],
            "egress": [
                dns_rule(),
                {
                    "to": [peer(computer.namespace, computer.labels("workspace"))],
                    "ports": [{"protocol": "TCP", "port": 8080}],
                },
                {
                    "to": [{"ipBlock": {"cidr": str(IPv4Network(relay_ip + "/32"))}}],
                    "ports": [{"protocol": "TCP", "port": 443}],
                },
                {
                    "to": [{"ipBlock": {"cidr": "0.0.0.0/0", "except": exclusions}}],
                    "ports": [{"protocol": "UDP"}],
                },
            ],
        },
    )
