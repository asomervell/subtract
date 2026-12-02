"""Exercise discovery and projected token refresh over a loopback API."""

from datetime import timedelta
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread
from unittest import TestCase
from unittest.mock import patch

from kubernetes.config import incluster_config

from poc_controller.kube import Kube


class DiscoveryHandler(BaseHTTPRequestHandler):
    responses = {
        "/version": {"gitVersion": "v1.36.0"},
        "/apis": {"apiVersion": "v1", "kind": "APIGroupList", "groups": []},
        "/api/v1": {
            "apiVersion": "v1",
            "kind": "APIResourceList",
            "groupVersion": "v1",
            "resources": [{"name": "namespaces", "namespaced": False, "kind": "Namespace", "verbs": ["get"]}],
        },
        "/api/v1/namespaces/test": {"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": "test"}},
    }

    def do_GET(self):
        authorized = self.headers.get("Authorization") == f"bearer {self.server.token}"
        data = json.dumps(self.responses.get(self.path, {}) if authorized else {"code": 401}).encode()
        self.send_response(200 if authorized else 401)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass


class LoopbackConfig(incluster_config.InClusterConfigLoader):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self._token_refresh_period = timedelta(0)

    def _load_config(self):
        super()._load_config()
        self.host = self.host.replace("https://", "http://", 1)


class KubernetesAuthTests(TestCase):
    def test_discovery_and_get_send_the_rotating_projected_token(self):
        with TemporaryDirectory() as directory, HTTPServer(("127.0.0.1", 0), DiscoveryHandler) as api:
            token = Path(directory, "token")
            ca = Path(directory, "ca.crt")
            api.token = "fixture-initial"
            token.write_text(api.token)
            ca.write_text("unused over loopback HTTP")
            thread = Thread(target=api.serve_forever)
            thread.start()
            try:
                self.check_projected_token(directory, api, token, ca)
            finally:
                api.shutdown()
                thread.join()

    def check_projected_token(self, directory, api, token, ca):
        with (
            patch.dict(os.environ, {
                "KUBERNETES_SERVICE_HOST": "127.0.0.1",
                "KUBERNETES_SERVICE_PORT": str(api.server_port),
            }),
            patch.object(incluster_config, "SERVICE_TOKEN_FILENAME", str(token)),
            patch.object(incluster_config, "SERVICE_CERT_FILENAME", str(ca)),
            patch.object(incluster_config, "InClusterConfigLoader", LoopbackConfig),
            patch("kubernetes.dynamic.discovery.tempfile.gettempdir", return_value=directory),
        ):
            kube = Kube()
            api.token = "fixture-rotated"
            token.write_text(api.token)
            namespace = kube.get("Namespace", "test")
            self.assertEqual("test", namespace["metadata"]["name"])
