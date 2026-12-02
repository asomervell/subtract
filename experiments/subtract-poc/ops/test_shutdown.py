import json
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

from shutdown import destroy, load_receipt, verify_backups


class ShutdownTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.project = SimpleNamespace(
            account="123456789012",
            directory=Path(self.directory.name),
            aws=Mock(),
            tofu=Mock(),
        )
        self.path = self.project.directory / "poc-down-receipt.json"
        self.receipt = {
            "account_id": self.project.account, "region": "us-west-1",
            "cluster": "subtract-poc", "database": "subtract-poc-database",
            "operation": "20261202030000-abcdef12", "volumes": ["vol-abc123"],
            "aurora_snapshot": "subtract-poc-down-20261202030000-abcdef12",
            "snapshots": {"vol-abc123": "snap-7025"},
        }

    def test_receipt_is_bound_to_the_dedicated_project(self):
        self.path.write_text(json.dumps(self.receipt))
        self.assertEqual(load_receipt(self.path, self.project), self.receipt)
        self.path.write_text(json.dumps({**self.receipt, "account_id": "123456789013"}))
        with self.assertRaises(ValueError):
            load_receipt(self.path, self.project)

    def test_shutdown_requires_encrypted_recovery_for_each_original_disk(self):
        aurora = {"DBClusterSnapshots": [{
            "Status": "available", "StorageEncrypted": True,
            "DBClusterIdentifier": self.receipt["database"],
        }]}
        disk = {"SnapshotId": "snap-7025", "VolumeId": "vol-abc123",
                "State": "completed", "Encrypted": True}
        self.project.aws.side_effect = [aurora, {"Snapshots": [{**disk, "Encrypted": False}]}]
        with self.assertRaises(ValueError):
            verify_backups(self.project, self.receipt)
        self.project.aws.side_effect = [aurora, {"Snapshots": [disk]}]
        verify_backups(self.project, self.receipt)

    def test_disk_absent_from_the_receipt_is_preserved(self):
        receipt = {**self.receipt, "infrastructure_removed": True}
        with patch("shutdown.workspace_volumes", return_value={"vol-ffff": object()}):
            with self.assertRaises(ValueError):
                destroy(self.project, self.path, receipt)
        self.project.aws.assert_not_called()
        self.project.tofu.assert_not_called()
