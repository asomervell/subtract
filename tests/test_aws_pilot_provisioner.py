import json
import os
import shlex
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


PILOT = Path(__file__).resolve().parents[1] / "experiments/wayland-browser/deploy/aws-pilot"
WORKSPACE = "member-" + "a" * 32
CLAIM = "b" * 64
NAMESPACE = f"subtract-{WORKSPACE}"
CLASS = f"subtract-storage-{CLAIM[:32]}"
KEY = "nodekey:" + "c" * 64
IMAGE = "registry.example/workspace@sha256:" + "d" * 64

COMMAND_STUB = r"""#!/usr/bin/env python3
import json
import os
import re
import sys
from pathlib import Path

command = Path(sys.argv[0]).name
args = sys.argv[1:]
root = Path(os.environ["WORKSPACE_FIXTURE"])
db = root / "cluster.json"
cluster = json.loads(db.read_text())

def resource_id(kind, name, namespace=""):
    return f"{kind.lower()}/{namespace}/{name}"

if command == "k3s":
    assert args.pop(0) == "kubectl"
    if args[:3] == ["get", "pv", "-o"]:
        storage_class = re.search(r"storageClassName=='([^']+)'", args[-1])[1]
        for name, kind, claim_uid in cluster["volumes"]:
            if kind == storage_class:
                print(name, claim_uid)
    elif args[:2] == ["get", "pv"]:
        assert args[2] == "new-volume"
        uid = "wrong-uid" if os.environ.get("WRONG_VOLUME") else "persistentvolumeclaim-uid"
        print(" ".join((cluster["namespace"], "workspace", uid, cluster["storage_class"])), end="")
    elif args[:3] == ["get", "pvc", "workspace"]:
        print(
            f"persistentvolumeclaim-uid {cluster['storage_class']} new-volume Bound",
            end="",
        )
    elif args[0] == "get":
        _, kind, name, *_ = args
        namespace = next((value.split("=", 1)[1] for value in args if value.startswith("--namespace=")), "")
        identity = cluster["resources"].get(resource_id(kind, name, namespace))
        if identity:
            print(" ".join(identity), end="")
    elif args == ["create", "-f", "-"]:
        manifest = sys.stdin.read()
        kind = re.search(r"^kind: (.+)$", manifest, re.M)[1].lower()
        name = re.search(r"^  name: (.+)$", manifest, re.M)[1]
        namespace = re.search(r"^  namespace: (.+)$", manifest, re.M)
        claim = re.search(r'^    subtractos.com/workspace-claim: "([^"]+)"$', manifest, re.M)[1]
        identifier = resource_id(kind, name, namespace[1] if namespace else "")
        assert identifier not in cluster["resources"]
        cluster["resources"][identifier] = [f"{kind}-uid", claim, ""]
        if kind == "namespace":
            cluster["namespace"] = name
        if kind == "storageclass":
            cluster["storage_class"] = name
        cluster["create_calls"].append(kind)
        db.write_text(json.dumps(cluster))
        if os.environ.get("UNCERTAIN_CREATE") == kind:
            sys.exit(1)
    elif args[:2] == ["apply", "-f"]:
        manifest = Path(args[2]).read_text()
        assert "kind: Namespace" not in manifest
        assert "kind: StorageClass" not in manifest
        assert "kind: PersistentVolumeClaim" not in manifest
        cluster["applied"] += 1
        db.write_text(json.dumps(cluster))
    else:
        assert args[1:4] == ["rollout", "status", "deployment/workspace"]
elif command == "openssl":
    assert args == ["rand", "-hex", "32"]
    print(os.environ["WORKSPACE_CLAIM"])
elif command == "tailcat":
    path = next(value.removeprefix("--key=") for value in args if value.startswith("--key="))
    Path(path).write_text("fake key material")
elif command == "systemctl":
    assert args[:2] == ["enable", "--now"]
    name = args[-1].removeprefix("subtract-tailcat@").removesuffix(".service")
    address = root / f"run/subtract-tailcat-{name}/address"
    address.parent.mkdir(parents=True, exist_ok=True)
    address.write_text("fake address")
elif command == "mv":
    assert args[0] == "-T"
    os.replace(*args[1:])
else:
    assert command in ("flock", "curl")
"""


class AwsPilotProvisionerTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.state = self.root / "state"
        self.database = self.root / "cluster.json"
        self.write_cluster({"resources": {}, "volumes": [], "create_calls": [], "applied": 0})

        self.script = self.root / "provision-workspace.sh"
        source = (PILOT / self.script.name).read_text()
        self.script.write_text(
            source.replace("state_root=/etc/subtract/workspaces", f"state_root={shlex.quote(str(self.state))}")
            .replace('"/run/subtract-tailcat-$name/address"', f'"{self.root}/run/subtract-tailcat-$name/address"')
        )
        for name in ("render-workspace.sh", "workspace.yaml"):
            shutil.copyfile(PILOT / name, self.root / name)

        command_dir = self.root / "bin"
        command_dir.mkdir()
        stub = command_dir / "command-stub"
        stub.write_text(COMMAND_STUB)
        stub.chmod(0o700)
        for name in ("k3s", "openssl", "tailcat", "systemctl", "mv", "flock", "curl"):
            (command_dir / name).symlink_to(stub)
        self.env = dict(
            os.environ, PATH=f"{command_dir}:{os.environ['PATH']}",
            WORKSPACE_FIXTURE=str(self.root), WORKSPACE_CLAIM=CLAIM,
        )

    def write_cluster(self, cluster):
        self.database.write_text(json.dumps(cluster))

    def read_cluster(self):
        return json.loads(self.database.read_text())

    def provision(self, workspace=WORKSPACE, port="22000", key=KEY, **env):
        return subprocess.run(
            ["/bin/bash", str(self.script), workspace, port, IMAGE, key],
            env={**self.env, **env}, capture_output=True, text=True, timeout=15,
        )

    def assert_ready(self, result):
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("ready", result.stdout)

    def test_lost_create_response_reuses_only_its_own_resources(self):
        failed = self.provision(UNCERTAIN_CREATE="namespace")
        self.assertNotEqual(failed.returncode, 0)
        self.assertEqual(self.read_cluster()["create_calls"], ["namespace"])
        self.assert_ready(self.provision())
        self.assert_ready(self.provision())
        self.assertEqual(
            self.read_cluster()["create_calls"], ["namespace", "storageclass", "persistentvolumeclaim"],
        )

    def test_existing_namespace_is_refused(self):
        cluster = self.read_cluster()
        cluster["resources"][f"namespace//{NAMESPACE}"] = ["existing-uid", "", ""]
        self.write_cluster(cluster)
        denied = self.provision()
        self.assertNotEqual(denied.returncode, 0)
        self.assertIn("namespace already exists", denied.stderr)
        self.assertEqual(self.read_cluster()["create_calls"], [])
        self.assertFalse((self.state / WORKSPACE).exists())

    def test_existing_pilot_state_is_refused(self):
        self.assertNotEqual(self.provision(workspace="andrew").returncode, 0)
        state = self.state / WORKSPACE
        state.mkdir(parents=True)
        (state / "config").write_text(f"WORKSPACE_PORT=22000\nCLIENT_PUBLIC_KEY={KEY}\n")
        denied = self.provision()
        self.assertNotEqual(denied.returncode, 0)
        self.assertIn("without a matching provisioning claim", denied.stderr)
        self.assertEqual(self.read_cluster()["create_calls"], [])

    def test_existing_volume_cannot_attach_to_a_new_workspace(self):
        cluster = self.read_cluster()
        cluster["volumes"] = [["saved-volume", CLASS, "previous-claim-uid"]]
        self.write_cluster(cluster)
        denied = self.provision()
        self.assertNotEqual(denied.returncode, 0)
        self.assertIn("Storage class already has a volume", denied.stderr)
        self.assertEqual(self.read_cluster()["create_calls"], ["namespace"])
        self.assertEqual(self.read_cluster()["applied"], 0)

    def test_existing_storage_class_is_not_adopted(self):
        cluster = self.read_cluster()
        cluster["resources"][f"storageclass//{CLASS}"] = ["other-class-uid", "", ""]
        self.write_cluster(cluster)
        denied = self.provision()
        self.assertNotEqual(denied.returncode, 0)
        self.assertIn("storageclass is missing or belongs to another provisioning claim", denied.stderr)
        self.assertEqual(self.read_cluster()["create_calls"], ["namespace"])

    def test_matching_persistent_volume_is_preserved_on_retry(self):
        self.assert_ready(self.provision())
        cluster = self.read_cluster()
        cluster["volumes"] = [["workspace-volume", CLASS, "persistentvolumeclaim-uid"]]
        self.write_cluster(cluster)
        self.assert_ready(self.provision())

        cluster = self.read_cluster()
        cluster["volumes"].append(["foreign-volume", CLASS, "foreign-claim-uid"])
        self.write_cluster(cluster)
        denied = self.provision()
        self.assertNotEqual(denied.returncode, 0)
        self.assertIn("Storage class already has a volume for another claim", denied.stderr)

    def test_replaced_namespace_is_refused_even_with_same_annotation(self):
        self.assert_ready(self.provision())
        cluster = self.read_cluster()
        cluster["resources"][f"namespace//{NAMESPACE}"][0] = "replacement-uid"
        self.write_cluster(cluster)
        denied = self.provision()
        self.assertNotEqual(denied.returncode, 0)
        self.assertIn("namespace was replaced", denied.stderr)
        self.assertEqual(self.read_cluster()["applied"], 1)

    def test_foreign_bound_volume_prevents_tailcat_start(self):
        denied = self.provision(WRONG_VOLUME="1")
        self.assertNotEqual(denied.returncode, 0)
        self.assertIn("bound volume belongs to another claim", denied.stderr)
        self.assertFalse((self.root / "run").exists())


if __name__ == "__main__":
    unittest.main()
