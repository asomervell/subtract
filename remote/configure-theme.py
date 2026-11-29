#!/usr/bin/env python3
"""Disable COSMIC blur before starting a dedicated remote desktop."""
import os
from pathlib import Path
import shutil


def configure_theme(config_home):
    # Keep builders consistent with generated themes so a mode change or theme
    # rebuild cannot immediately restore the expensive, flickering blur path.
    for mode in ('Dark', 'Light', 'Dark.Builder', 'Light.Builder'):
        theme = config_home / 'cosmic' / f'com.system76.CosmicTheme.{mode}' / 'v2'
        for name in ('frosted_windows', 'frosted_system_interface', 'frosted_panel',
                     'frosted_applets', 'frosted_maximized_apps'):
            path = theme / name
            if not path.exists() or path.read_text().strip() == 'false':
                continue
            backup = path.with_name(name + '.before-subtract-remote')
            if not backup.exists():
                shutil.copy2(path, backup)
            path.write_text('false\n')


if __name__ == '__main__':
    configure_theme(Path(os.environ.get('XDG_CONFIG_HOME', Path.home() / '.config')))
