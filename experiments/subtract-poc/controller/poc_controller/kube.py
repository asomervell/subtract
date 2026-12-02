"""Small Kubernetes adapter that refuses resources owned by another Computer."""

from kubernetes import client, config
from kubernetes.dynamic import DynamicClient
from kubernetes.dynamic.exceptions import ConflictError, NotFoundError

from .resources import COMPONENT, COMPUTER, MANAGED, MANAGER, OWNER


VERSIONS = {
    "Deployment": "apps/v1",
    "NetworkPolicy": "networking.k8s.io/v1",
    "RuntimeClass": "node.k8s.io/v1",
    "StorageClass": "storage.k8s.io/v1",
    "VolumeAttachment": "storage.k8s.io/v1",
}
TIMEOUT = (4, 10)


class OwnershipError(Exception):
    """A managed name exists with a different owner or immutable identifier."""


class Kube:
    def __init__(self):
        config.load_incluster_config()
        self.api = DynamicClient(client.ApiClient())

    def resource(self, kind):
        return self.api.resources.get(api_version=VERSIONS.get(kind, "v1"), kind=kind)

    def get(self, kind, name, namespace=None):
        try:
            return self.resource(kind).get(name=name, namespace=namespace, _request_timeout=TIMEOUT).to_dict()
        except NotFoundError:
            return None

    def list(self, kind, *, namespace=None, selector=None):
        params = {"_request_timeout": TIMEOUT}
        if namespace is not None:
            params["namespace"] = namespace
        if selector is not None:
            params["label_selector"] = selector
        return self.resource(kind).get(**params).to_dict().get("items", [])

    def create(self, definition):
        name = definition["metadata"]["name"]
        namespace = definition["metadata"].get("namespace")
        try:
            return self.resource(definition["kind"]).create(
                body=definition, namespace=namespace, _request_timeout=TIMEOUT
            ).to_dict()
        except ConflictError:
            stored = self.get(definition["kind"], name, namespace)
            return self.check_owner(definition, stored)

    def ensure(self, definition):
        name = definition["metadata"]["name"]
        namespace = definition["metadata"].get("namespace")
        stored = self.get(definition["kind"], name, namespace)
        if stored is None:
            return self.create(definition)
        return self.check_owner(definition, stored)

    def apply(self, definition):
        name = definition["metadata"]["name"]
        namespace = definition["metadata"].get("namespace")
        stored = self.get(definition["kind"], name, namespace)
        if stored is None:
            return self.create(definition)
        self.check_owner(definition, stored)
        if contains(stored, definition):
            return stored
        body = {
            **definition,
            "metadata": {**definition["metadata"], "resourceVersion": stored["metadata"]["resourceVersion"]},
        }
        return self.resource(definition["kind"]).server_side_apply(
            name=name,
            body=body,
            namespace=namespace,
            field_manager=MANAGER,
            force_conflicts=True,
            _request_timeout=TIMEOUT,
        ).to_dict()

    def update(self, stored, patch):
        metadata = stored["metadata"]
        body = {
            **patch,
            "metadata": {**patch.get("metadata", {}), "resourceVersion": metadata["resourceVersion"]},
        }
        return self.resource(stored["kind"]).patch(
            name=metadata["name"],
            namespace=metadata.get("namespace"),
            body=body,
            content_type="application/merge-patch+json",
            _request_timeout=TIMEOUT,
        ).to_dict()

    @staticmethod
    def check_owner(definition, stored):
        identity = definition["metadata"].get("labels", {})
        current = stored["metadata"].get("labels", {}) if stored else {}
        if (
            not stored
            or stored["metadata"].get("deletionTimestamp")
            or any(identity.get(key) != current.get(key) for key in (MANAGED, OWNER, COMPUTER, COMPONENT))
        ):
            raise OwnershipError(f"Unexpected ownership of {definition['kind']} {definition['metadata']['name']}")
        return stored


def contains(actual, desired):
    if isinstance(desired, dict):
        return isinstance(actual, dict) and all(
            key in actual and contains(actual[key], value) for key, value in desired.items()
        )
    if isinstance(desired, list):
        return isinstance(actual, list) and len(actual) == len(desired) and all(
            contains(left, right) for left, right in zip(actual, desired)
        )
    return actual == desired
