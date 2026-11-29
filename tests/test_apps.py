import importlib.machinery
import importlib.util
import os
from pathlib import Path
import tempfile
import unittest

loader = importlib.machinery.SourceFileLoader('apps', str(Path(__file__).parents[1] / 'bin/subtract-apps'))
spec = importlib.util.spec_from_loader(loader.name, loader)
apps = importlib.util.module_from_spec(spec)
loader.exec_module(apps)


class ApplicationsTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)

    def tearDown(self):
        self.temp.cleanup()

    def entry(self, root, name, contents):
        path = self.root / root / 'applications' / (name + '.desktop')
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text('[Desktop Entry]\nType=Application\n' + contents)
        return path

    def test_missing_chrome_uses_installed_browser_without_losing_other_favorites(self):
        firefox = self.entry('system', 'firefox', 'Exec=/bin/sh %u\n')
        files = self.entry('system', 'files', 'Exec=/bin/sh %U\n')
        result, missing = apps.resolved_favorites(['google-chrome', 'files', 'firefox'],
                                                   {'firefox': firefox, 'files': files})
        self.assertEqual(result, ['firefox', 'files'])
        self.assertEqual(missing, ['google-chrome'])

    def test_hidden_user_override_blocks_system_entry(self):
        self.entry('user', 'browser', 'Hidden=true\n')
        self.entry('system', 'browser', 'Exec=/bin/sh\n')
        found = apps.application_files([self.root / 'user', self.root / 'system'])
        self.assertFalse(apps.launchable(found['browser']))

    def test_nested_flatpak_id(self):
        self.entry('system', 'org/example/App', 'Exec=/bin/sh\n')
        self.assertIn('org-example-App', apps.application_files([self.root / 'system']))

    def test_tryexec_and_environment_wrapper(self):
        missing = self.entry('system', 'missing', 'TryExec=/not-installed\nExec=/bin/sh\n')
        wrapped = self.entry('system', 'wrapped', 'Exec=env OZONE_PLATFORM=wayland /bin/sh %u\n')
        self.assertFalse(apps.launchable(missing))
        self.assertTrue(apps.launchable(wrapped))

    def test_desktop_file_is_never_executed(self):
        marker = self.root / 'must-not-exist'
        entry = self.entry('system', 'untrusted', f'Exec=/bin/sh -c "touch {marker}"\n')
        self.assertTrue(apps.launchable(entry))
        self.assertFalse(marker.exists())

    def test_generated_ron_trailing_comma(self):
        self.assertEqual(apps.parse_favorites('["one", "two",\n]'), ['one', 'two'])
        with self.assertRaises(ValueError):
            apps.parse_favorites('[42]')


if __name__ == '__main__':
    unittest.main()
