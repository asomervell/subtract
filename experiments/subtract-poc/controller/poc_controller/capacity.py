"""Reserve node headroom using Kubernetes scheduler requests."""

from decimal import Decimal

from kubernetes.utils.quantity import parse_quantity

from .resources import ANNOTATION, COMPONENT, COMPUTER, MANAGED, MANAGER, POOL, SANDBOX_SLOT, SIZES


DIMENSIONS = ("cpu", "memory", SANDBOX_SLOT)
HEADROOM = Decimal("0.8")


def request(values=None):
    values = values or {}
    return tuple(parse_quantity(values.get(name, "0")) for name in DIMENSIONS)


def add(left, right):
    return tuple(a + b for a, b in zip(left, right))


def maximum(left, right):
    return tuple(max(a, b) for a, b in zip(left, right))


def pod_request(pod):
    """Match scheduler requests, including restartable init sidecars."""
    spec = pod["spec"]
    main = request()
    for container in spec.get("containers", []):
        main = add(main, request(container.get("resources", {}).get("requests")))
    sidecars = init_peak = request()
    for container in spec.get("initContainers", []):
        current = request(container.get("resources", {}).get("requests"))
        init_peak = maximum(init_peak, add(sidecars, current))
        if container.get("restartPolicy") == "Always":
            sidecars = add(sidecars, current)
    total = maximum(add(main, sidecars), init_peak)
    global_requests = spec.get("resources", {}).get("requests", {})
    # Pod-level requests override CPU/memory after container aggregation.
    total = tuple(parse_quantity(global_requests.get(key, value)) for key, value in zip(DIMENSIONS, total))
    return add(total, request(spec.get("overhead")))


def size_request(size, overhead):
    cpu, memory, *_ = SIZES[size]
    return add(request({"cpu": cpu, "memory": memory}), overhead)


def node_ready(node):
    return (
        not node.get("spec", {}).get("unschedulable")
        and not node["metadata"].get("deletionTimestamp")
        and any(
            condition["type"] == "Ready" and condition["status"] == "True"
            for condition in node.get("status", {}).get("conditions", [])
        )
    )


def assign_node(nodes, pods, deployments, runtime, computer, size, *, zone=None, allowed_zones=None):
    """Choose a compatible node without consuming its last 20% of CPU/RAM."""
    overhead = request(runtime.get("overhead", {}).get("podFixed"))
    if overhead[1] <= 0 or overhead[2] <= 0:
        raise ValueError("Nitro RuntimeClass must account for memory and sandbox slots")
    runtime_labels = runtime.get("scheduling", {}).get("nodeSelector", {})
    current, reservations = {}, {}
    names = {
        item["metadata"]["name"]: item["metadata"].get("labels", {}).get("kubernetes.io/hostname")
        for item in nodes
    }

    def key(meta, node):
        labels = meta.get("labels", {})
        workspace = (
            labels.get(MANAGED) == MANAGER
            and labels.get(COMPONENT) == "workspace"
            and COMPUTER in labels
        )
        if workspace:
            return (node, meta["namespace"], labels[COMPUTER])
        return (node, meta["namespace"], meta.get("uid", meta["name"]))

    for pod in pods:
        if pod.get("status", {}).get("phase") in ("Succeeded", "Failed"):
            continue
        node = names.get(pod["spec"].get("nodeName"))
        if node:
            identity = key(pod["metadata"], node)
            current[identity] = add(current.get(identity, request()), pod_request(pod))

    for deployment in deployments:
        meta = deployment["metadata"]
        spec = deployment["spec"]
        annotations = meta.get("annotations", {})
        if spec.get("replicas", 1):
            template = spec["template"]["spec"]
            node = template.get("nodeSelector", {}).get("kubernetes.io/hostname")
            active_size = annotations.get(ANNOTATION + "size")
            if node and active_size in SIZES:
                identity = key(meta, node)
                reservations[identity] = size_request(active_size, overhead)
        previous_node = annotations.get(ANNOTATION + "rollback-node")
        previous_size = annotations.get(ANNOTATION + "rollback-size")
        if previous_node and previous_size in SIZES:
            identity = key(meta, previous_node)
            reservations[identity] = maximum(
                reservations.get(identity, request()), size_request(previous_size, overhead)
            )

    target = size_request(size, overhead)
    ranked = []
    for node in nodes:
        labels = node["metadata"].get("labels", {})
        hostname = labels.get("kubernetes.io/hostname")
        node_zone = labels.get("topology.kubernetes.io/zone")
        if (
            not hostname
            or labels.get(POOL) != "sandbox"
            or not node_ready(node)
            or any(labels.get(name) != value for name, value in runtime_labels.items())
            or (zone and node_zone != zone)
            or (allowed_zones is not None and node_zone not in allowed_zones)
        ):
            continue
        sum_use = request()
        for identity in current.keys() | reservations.keys():
            if identity[0] == hostname and identity[1:] != (computer.namespace, computer.name):
                sum_use = add(sum_use, maximum(current.get(identity, request()), reservations.get(identity, request())))
        cpu, memory, slots = request(node.get("status", {}).get("allocatable"))
        demand = add(sum_use, target)
        if demand[0] <= cpu * HEADROOM and demand[1] <= memory * HEADROOM and demand[2] <= slots:
            ranked.append((demand[1] / memory, demand[0] / cpu, hostname))
    # Pack compatible nodes to leave an empty node available for a large
    # workspace, with a deterministic hostname tie-break.
    return max(ranked)[2] if ranked else None
