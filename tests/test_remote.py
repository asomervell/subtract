import importlib.machinery
import importlib.util
from pathlib import Path
import tempfile
import stat
from types import SimpleNamespace
import unittest
from unittest import mock

loader = importlib.machinery.SourceFileLoader('remote', str(Path(__file__).parents[1] / 'bin/subtract-remote'))
spec = importlib.util.spec_from_loader(loader.name, loader)
remote = importlib.util.module_from_spec(spec)
loader.exec_module(remote)

renderer_loader = importlib.machinery.SourceFileLoader(
    'render_environment', str(Path(__file__).parents[1] / 'remote/render-environment.py'))
renderer_spec = importlib.util.spec_from_loader(renderer_loader.name, renderer_loader)
renderer = importlib.util.module_from_spec(renderer_spec)
renderer_loader.exec_module(renderer)

theme_loader = importlib.machinery.SourceFileLoader(
    'remote_theme', str(Path(__file__).parents[1] / 'remote/configure-theme.py'))
theme_spec = importlib.util.spec_from_loader(theme_loader.name, theme_loader)
theme = importlib.util.module_from_spec(theme_spec)
theme_loader.exec_module(theme)


class RemoteTest(unittest.TestCase):
    def test_remote_blur_override_preserves_originals_and_theme_colors(self):
        with tempfile.TemporaryDirectory() as directory:
            config = Path(directory)
            paths = []
            for mode in ('Dark', 'Light', 'Dark.Builder', 'Light.Builder'):
                folder = config / 'cosmic' / f'com.system76.CosmicTheme.{mode}' / 'v2'
                folder.mkdir(parents=True)
                path = folder / 'frosted_windows'
                path.write_text('true\n')
                (folder / 'accent').write_text('custom accent\n')
                paths.append(path)
            theme.configure_theme(config)
            for path in paths:
                self.assertEqual(path.read_text(), 'false\n')
                self.assertEqual(path.with_name(path.name + '.before-subtract-remote').read_text(), 'true\n')
                self.assertEqual((path.parent / 'accent').read_text(), 'custom accent\n')
                path.write_text('true\n')
            theme.configure_theme(config)
            for path in paths:
                self.assertEqual(path.read_text(), 'false\n')
                self.assertEqual(path.with_name(path.name + '.before-subtract-remote').read_text(), 'true\n')

    def test_existing_profiles_keep_software_rendering(self):
        with tempfile.TemporaryDirectory() as directory:
            env = renderer.renderer_environment(Path(directory), {}, 'host')
            self.assertEqual(env['WLR_RENDERER'], 'pixman')
            self.assertEqual(env['LIBGL_ALWAYS_SOFTWARE'], '1')

    def test_gpu_profile_clears_inherited_software_overrides(self):
        with tempfile.TemporaryDirectory() as directory:
            config = Path(directory)
            (config / 'renderer').write_text('gpu\n')
            (config / 'render-node').write_text('/dev/dri/renderD128\n')
            actual_stat = Path.stat

            def device_stat(path, *args, **kwargs):
                if str(path) == '/dev/dri/renderD128':
                    return SimpleNamespace(st_mode=stat.S_IFCHR | 0o660)
                return actual_stat(path, *args, **kwargs)

            with mock.patch.object(Path, 'stat', device_stat), mock.patch.object(renderer.os, 'access', return_value=True):
                env = renderer.renderer_environment(config, {
                    'LIBGL_ALWAYS_SOFTWARE': '1', 'GALLIUM_DRIVER': 'llvmpipe',
                    'MESA_LOADER_DRIVER_OVERRIDE': 'swrast', 'WAYLAND_DISPLAY': 'wayland-0'}, 'desktop')
            self.assertEqual(env['WLR_RENDERER'], 'gles2')
            self.assertEqual(env['WLR_RENDERER_ALLOW_SOFTWARE'], '0')
            self.assertEqual(env['WAYLAND_DISPLAY'], 'wayland-0')
            self.assertNotIn('LIBGL_ALWAYS_SOFTWARE', env)
            self.assertNotIn('GALLIUM_DRIVER', env)
            self.assertNotIn('MESA_LOADER_DRIVER_OVERRIDE', env)

    def test_gpu_profile_rejects_missing_device_without_fallback(self):
        with tempfile.TemporaryDirectory() as directory:
            config = Path(directory)
            (config / 'renderer').write_text('gpu\n')
            (config / 'render-node').write_text('/dev/dri/renderD999999\n')
            with self.assertRaises(OSError):
                renderer.renderer_environment(config, {}, 'host')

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
