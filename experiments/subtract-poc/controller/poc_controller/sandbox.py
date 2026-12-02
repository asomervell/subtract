"""Pin the isolated guest's local metadata and credential policy."""

from base64 import b64decode
from binascii import Error
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory


POLICY = "sandbox.amazonaws.com/policy"
GENERATOR = "/usr/local/bin/eks-nitro-sandbox-genpolicy"


def attach_policy(deployment):
    template = deployment["spec"]["template"]
    with TemporaryDirectory() as directory:
        manifest = Path(directory, "pod.json")
        output = Path(directory, "policy.b64")
        manifest.write_text(json.dumps({"kind": "Pod", "apiVersion": "v1", **template}))
        subprocess.run(
            [
                GENERATOR, "--profile", "isolated", "--deny-imds", "--with-sa-token=false",
                "--skip-image-fetch", "--output-file-b64", output, manifest,
            ],
            capture_output=True, check=True, timeout=30,
        )
        generated = output.read_text().strip()
    try:
        if not b64decode(generated, validate=True):
            raise ValueError("The Nitro policy generator returned an empty policy")
    except Error as error:
        raise ValueError("The Nitro policy generator returned an invalid policy") from error
    template["metadata"]["annotations"][POLICY] = generated
    return deployment
