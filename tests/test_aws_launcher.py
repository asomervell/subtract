import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


class AwsLauncherTest(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name)
        self.record = self.path / 'aws.json'
        self.download = self.path / 'download.json'
        self.env = dict(os.environ, PATH=f'{self.path}{os.pathsep}{os.environ["PATH"]}',
                        MOCK_AWS_RECORD=str(self.record), MOCK_DOWNLOAD=str(self.download),
                        MOCK_AWS_EXIT='0', MOCK_CURL_EXIT='0')
        self.mock('aws', '''
import json, os, pathlib, sys
args = sys.argv[1:]
data = pathlib.Path(args[args.index('--user-data') + 1].removeprefix('file://'))
pathlib.Path(os.environ['MOCK_AWS_RECORD']).write_text(json.dumps({
    'args': args, 'user_data': data.read_text(), 'user_data_path': str(data)}))
sys.exit(int(os.environ['MOCK_AWS_EXIT']))
''')
        self.mock('curl', '''
import json, os, pathlib, sys
args = sys.argv[1:]
pathlib.Path(os.environ['MOCK_DOWNLOAD']).write_text(json.dumps(args))
if os.environ['MOCK_CURL_EXIT'] != '0':
    sys.exit(int(os.environ['MOCK_CURL_EXIT']))
pathlib.Path(args[args.index('-o') + 1]).write_text('#!/bin/bash\\nexit 0\\n')
''')

    def mock(self, name, source):
        target = self.path / name
        target.write_text(f'#!{sys.executable}\n{source}')
        target.chmod(0o755)

    def launch(self, *extra, piped=False):
        args = ['key with spaces', 'subnet-example', 'sg-example', *extra]
        command = ['bash', '-s', '--'] if piped else ['bash', str(ROOT / 'aws-minimal.sh')]
        return subprocess.run(command + args, env=self.env, cwd=self.path, text=True,
                              input=(ROOT / 'aws-minimal.sh').read_text() if piped else None,
                              capture_output=True)

    def test_local_bootstrap_and_aws_options(self):
        result = self.launch('--region', 'us-west-2', '--profile', 'demo', '--dry-run')
        self.assertEqual(result.returncode, 0, result.stderr)
        record = json.loads(self.record.read_text())
        args = record['args']
        self.assertEqual(args[:2], ['ec2', 'run-instances'])
        self.assertEqual(args[args.index('--key-name') + 1], 'key with spaces')
        self.assertEqual(args[-5:], ['--region', 'us-west-2', '--profile', 'demo', '--dry-run'])
        self.assertIn('/server-minimal/26.04/stable/current/arm64/', args[args.index('--image-id') + 1])
        self.assertEqual(record['user_data'], (ROOT / 'aws-user-data.sh').read_text())
        self.assertFalse(self.download.exists())

    def test_piped_launcher_downloads_bootstrap_and_cleans_up(self):
        result = self.launch(piped=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('https://subtractos.com/aws-user-data.sh', json.loads(self.download.read_text()))
        record = json.loads(self.record.read_text())
        self.assertEqual(record['user_data'], '#!/bin/bash\nexit 0\n')
        self.assertFalse(Path(record['user_data_path']).parent.exists())

    def test_download_failure_prevents_launch(self):
        self.env['MOCK_CURL_EXIT'] = '22'
        result = self.launch(piped=True)
        self.assertEqual(result.returncode, 22)
        self.assertFalse(self.record.exists())
        args = json.loads(self.download.read_text())
        self.assertFalse(Path(args[args.index('-o') + 1]).parent.exists())

    def test_aws_failure_is_preserved_and_tempfile_removed(self):
        self.env['MOCK_AWS_EXIT'] = '255'
        result = self.launch('--dry-run', piped=True)
        self.assertEqual(result.returncode, 255)
        record = json.loads(self.record.read_text())
        self.assertFalse(Path(record['user_data_path']).parent.exists())

    def test_missing_arguments_do_not_launch(self):
        result = subprocess.run(['bash', str(ROOT / 'aws-minimal.sh')], env=self.env,
                                text=True, capture_output=True)
        self.assertEqual(result.returncode, 2)
        self.assertIn('Usage:', result.stderr)
        self.assertFalse(self.record.exists())


if __name__ == '__main__':
    unittest.main()
