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
        self.assertIn('-localhost yes', unit)
        self.assertIn('User=testuser', unit)
        self.assertIn('PAMName=login', unit)
        self.assertIn('XDG_RUNTIME_DIR=/run/user/1001', unit)
        self.assertIn('"/home/test user%%home/.config/subtract/remote/passwd"', unit)

    def test_hidpi_physical_geometry_is_used(self):
        unit = remote.unit_text('testuser', Path('/home/testuser'), 1001, '3024x1850')
        self.assertIn('-geometry 3024x1850', unit)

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


if __name__ == '__main__':
    unittest.main()
