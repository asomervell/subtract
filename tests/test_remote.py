import importlib.machinery
import importlib.util
from pathlib import Path
import tempfile
import unittest

loader = importlib.machinery.SourceFileLoader('remote', str(Path(__file__).parents[1] / 'bin/subtract-remote'))
spec = importlib.util.spec_from_loader(loader.name, loader)
remote = importlib.util.module_from_spec(spec)
loader.exec_module(remote)


class RemoteTest(unittest.TestCase):
    def test_localhost_and_home_quoting(self):
        unit = remote.unit_text('testuser', Path('/home/test user%home'), 1001)
        self.assertIn('User=testuser', unit)
        self.assertIn('PAMName=login', unit)
        self.assertIn('XDG_RUNTIME_DIR=/run/user/1001', unit)
        self.assertIn('"/home/test user%%home/.config/subtract/remote/session.sh"', unit)
        self.assertNotIn('tigervnc', unit)

    def test_hidpi_physical_geometry_is_used(self):
        config = remote.host_config(Path('/home/testuser/.config/subtract/remote'), '3024', '1850', 30)
        self.assertIn('3024x1850@60Hz', config)
        self.assertIn('xwayland disable', config)

    def test_update_rate_can_be_selected_without_changing_access(self):
        config = remote.host_config(Path('/home/testuser/.config/subtract/remote'), '1920', '1200', 24)
        self.assertIn('1920x1200@60Hz', config)
        self.assertNotIn('x11', config)

    def test_shortcut_preserves_existing_and_is_idempotent(self):
        with tempfile.TemporaryDirectory() as directory:
            home = Path(directory)
            path = home / '.config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom'
            path.parent.mkdir(parents=True)
            original = '{ (modifiers: [Super], key: "z"): System(Terminal), }\n'
            path.write_text(original)
            remote.add_shortcut(home)
            once = path.read_text()
            remote.add_shortcut(home)
            self.assertEqual(path.read_text(), once)
            self.assertIn('System(Terminal)', once)
            self.assertEqual(path.with_suffix('.before-subtract-remote').read_text(), original)

    def test_existing_fallback_is_not_reassigned(self):
        with tempfile.TemporaryDirectory() as directory:
            home = Path(directory)
            path = home / '.config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom'
            path.parent.mkdir(parents=True)
            original = '{(modifiers: [Alt, Ctrl], key: "space"): System(Terminal)}'
            path.write_text(original)
            remote.add_shortcut(home)
            self.assertEqual(path.read_text(), original)

    def test_native_output_geometry_ignores_disabled_and_invalid_outputs(self):
        path = Path(__file__).parents[1] / 'remote/track-display.py'
        loader = importlib.machinery.SourceFileLoader('native_tracker', str(path))
        spec = importlib.util.spec_from_loader(loader.name, loader)
        tracker = importlib.util.module_from_spec(spec)
        loader.exec_module(tracker)
        outputs = [
            {'active': False, 'current_mode': {'width': 3024, 'height': 1850}},
            {'active': True, 'current_mode': None},
            {'active': True, 'current_mode': {'width': 1920, 'height': 1200}},
        ]
        self.assertEqual(tracker.active_geometry(outputs), (1920, 1200))
        self.assertIsNone(tracker.active_geometry([{'active': True, 'current_mode': {'width': 0, 'height': 0}}]))

    def test_runtime_configuration_files_stay_private(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'wayvnc.conf'
            remote.private_write(path, 'first\n')
            path.chmod(0o644)
            remote.private_write(path, 'second\n')
            self.assertEqual(path.read_text(), 'second\n')
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)


if __name__ == '__main__':
    unittest.main()
