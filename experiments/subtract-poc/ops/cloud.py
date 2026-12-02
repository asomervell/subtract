"""AWS access for the isolated Subtract proof of concept."""

import contextlib
import json
import os
import re
import signal
import socket
import subprocess
import tempfile
import time
import urllib.parse
from pathlib import Path


POC = Path(__file__).resolve().parent.parent
REGION = "us-west-1"
_EXCLUDED = {"940083636136", "299248408064"}
RDS_CA_URL = "https://truststore.pki.rds.amazonaws.com/us-west-1/us-west-1-bundle.pem"
RDS_CONTAINER_CA = "/etc/subtract-poc/rds-ca.pem"
PLATFORM_NAMESPACE = "subtract-platform"


def execute(command, *, data=None, env=None, capture=False):
    return subprocess.run(
        command, input=data, text=True, env=env, check=True,
        stdout=subprocess.PIPE if capture else None,
    ).stdout


class Project:
    def __init__(self, account=None):
        expected = account or os.environ.get("SUBTRACT_POC_ACCOUNT_ID", "")
        if not re.fullmatch(r"[0-9]{12}", expected) or expected in _EXCLUDED:
            raise ValueError("Set SUBTRACT_POC_ACCOUNT_ID to the dedicated POC member account.")
        self.profile = os.environ.get("SUBTRACT_POC_AWS_PROFILE", "subtract-poc")
        self.account = expected
        default_state = Path.home() / "Library/Application Support/Subtract POC"
        self.directory = Path(os.environ.get("SUBTRACT_POC_STATE_DIR", default_state)).expanduser().resolve()
        self.directory.mkdir(mode=0o700, parents=True, exist_ok=True)
        self.state = self.directory / "terraform.tfstate"
        self.environment = {
            **os.environ, "AWS_PROFILE": self.profile, "AWS_REGION": REGION,
            "TF_DATA_DIR": str(self.directory / "tofu-data"),
        }
        identity = self.aws("sts", "get-caller-identity")
        if identity["Account"] != expected:
            raise ValueError("The AWS CLI did not authenticate to the configured POC account.")

    def aws_command(self, *args, profile=None):
        return ["aws", "--profile", profile or self.profile, "--region", REGION,
                "--no-cli-pager", *args]

    def aws(self, *args, profile=None, body=None):
        command = self.aws_command(*args, profile=profile)
        if body is None:
            response = execute([*command, "--output", "json"], capture=True)
        else:
            with tempfile.NamedTemporaryFile(mode="w", dir=self.directory) as file:
                json.dump(body, file)
                file.flush()
                response = execute([*command, "--cli-input-json", f"file://{file.name}",
                                    "--output", "json"], capture=True)
        return json.loads(response) if response.strip() else {}

    def tofu(self, action, *args, capture=False):
        return execute(
            ["tofu", f"-chdir={POC / 'infra'}", action, *args], capture=capture, env=self.environment
        )

    def outputs(self):
        output = self.tofu("output", "-json", f"-state={self.state}", capture=True)
        settings = {key: obj["value"] for key, obj in json.loads(output).items()}
        if settings.get("account_id") != self.account or settings.get("region") != REGION:
            raise ValueError("The OpenTofu state does not belong to this POC account and region.")
        return settings

    def get_parameter(self, name):
        result = subprocess.run(
            self.aws_command("ssm", "get-parameter", "--name", name, "--with-decryption",
                             "--output", "json"),
            text=True, capture_output=True,
        )
        if result.returncode:
            if "ParameterNotFound" in result.stderr:
                return None
            raise RuntimeError(f"Could not read POC parameter {name}.")
        return json.loads(result.stdout)["Parameter"]["Value"]

    def put_parameter(self, name, value, *, overwrite=False):
        if not name.startswith("/subtract-poc/runtime/"):
            raise ValueError("Runtime parameters must be in /subtract-poc/runtime/.")
        self.aws("ssm", "put-parameter", body={
            "Name": name, "Type": "SecureString", "Value": value, "Overwrite": overwrite,
        })

    def command_on_relay(self, settings, label, script):
        instance = settings["relay_instance_id"]
        response = self.aws("ssm", "send-command", body={
            "InstanceIds": [instance],
            "DocumentName": "AWS-RunShellScript",
            "Comment": label,
            "Parameters": {"commands": [script], "executionTimeout": ["900"]},
        })
        command = response["Command"]["CommandId"]
        for _ in range(160):
            results = self.aws("ssm", "list-command-invocations", "--command-id", command,
                               "--instance-id", instance)["CommandInvocations"]
            status = results[0]["Status"] if results else "Pending"
            if status == "Success":
                return
            if status not in {"Pending", "InProgress", "Delayed"}:
                raise RuntimeError(f"Relay command {command} ended with {status}.")
            time.sleep(6)
        raise RuntimeError(f"Relay command {command} did not complete.")

    @contextlib.contextmanager
    def tunnel(self, settings, host, remote_port):
        with socket.socket() as port:
            port.bind(("127.0.0.1", 0))
            local_port = port.getsockname()[1]
        arguments = json.dumps({"host": [host], "portNumber": [str(remote_port)],
                                "localPortNumber": [str(local_port)]})
        command = self.aws_command(
            "ssm", "start-session", "--target", settings["relay_instance_id"],
            "--document-name", "AWS-StartPortForwardingSessionToRemoteHost",
            "--parameters", arguments,
        )
        with tempfile.TemporaryFile(mode="w+") as output:
            process = subprocess.Popen(command, stdout=output, stderr=output, stdin=subprocess.DEVNULL,
                                       start_new_session=True)
            try:
                for _ in range(120):
                    if process.poll() is not None:
                        output.seek(0)
                        raise RuntimeError(f"SSM tunnel exited: {output.read()[-1200:]}")
                    try:
                        with socket.create_connection(("127.0.0.1", local_port), timeout=0.25):
                            break
                    except OSError:
                        time.sleep(0.25)
                else:
                    raise RuntimeError(f"SSM tunnel to {host} did not become ready.")
                yield local_port
            finally:
                with contextlib.suppress(ProcessLookupError):
                    os.killpg(process.pid, signal.SIGINT)
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    with contextlib.suppress(ProcessLookupError):
                        os.killpg(process.pid, signal.SIGKILL)
                    process.wait()
                with contextlib.suppress(ProcessLookupError):
                    os.killpg(process.pid, signal.SIGTERM)
                output.seek(0)
                session = re.search(r"Starting session with SessionId: ([A-Za-z0-9_-]+)", output.read())
                if session:
                    result = subprocess.run(self.aws_command("ssm", "terminate-session", "--session-id", session[1]),
                                            text=True, capture_output=True)
                    if result.returncode and "Session is not in a valid state" not in result.stderr:
                        raise RuntimeError("AWS did not confirm the Session Manager tunnel closed.")

    @contextlib.contextmanager
    def cluster(self, settings):
        host = urllib.parse.urlsplit(settings["cluster_endpoint"]).hostname
        with self.tunnel(settings, host, 443) as local_port:
            config = {
                "apiVersion": "v1", "kind": "Config",
                "clusters": [{"name": "poc", "cluster": {
                    "server": f"https://127.0.0.1:{local_port}", "tls-server-name": host,
                    "certificate-authority-data": settings["cluster_ca"],
                }}],
                "users": [{"name": "poc", "user": {"exec": {
                    "apiVersion": "client.authentication.k8s.io/v1beta1", "command": "aws",
                    "args": ["--profile", self.profile, "--region", REGION, "eks", "get-token",
                             "--cluster-name", settings["cluster_name"]],
                    "interactiveMode": "Never",
                }}}],
                "contexts": [{"name": "poc", "context": {"cluster": "poc", "user": "poc"}}],
                "current-context": "poc",
            }
            with tempfile.NamedTemporaryFile(mode="w", dir=self.directory) as file:
                json.dump(config, file)
                file.flush()
                yield ["kubectl", "--kubeconfig", file.name]

    @contextlib.contextmanager
    def database(self, settings):
        secret = self.aws("secretsmanager", "get-secret-value",
                          "--secret-id", settings["aurora_master_secret_arn"])
        identity = json.loads(secret["SecretString"])
        host = settings["aurora_endpoint"]
        with tempfile.NamedTemporaryFile(dir=self.directory) as ca:
            execute(["curl", "--fail", "--silent", "--show-error", "--retry", "3", RDS_CA_URL,
                     "--output", ca.name])
            with self.tunnel(settings, host, 5432) as port:
                environment = {
                    **os.environ, "PGHOST": host, "PGHOSTADDR": "127.0.0.1", "PGPORT": str(port),
                    "PGUSER": identity["username"], "PGPASSWORD": identity["password"],
                    "PGDATABASE": settings["database_name"], "PGSSLMODE": "verify-full",
                    "PGSSLROOTCERT": ca.name, "PGCONNECT_TIMEOUT": "10",
                }
                yield environment
