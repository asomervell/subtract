#!/usr/bin/env python3
"""Give D-Bus activated apps the inner Wayland display, not the outer VNC display."""
import os
from pathlib import Path
import subprocess
import time

keys = ['DISPLAY', 'WAYLAND_DISPLAY', 'XAUTHORITY', 'XDG_RUNTIME_DIR', 'XDG_DATA_DIRS',
        'XDG_CURRENT_DESKTOP', 'XDG_SESSION_DESKTOP', 'XDG_SESSION_TYPE', 'LANG',
        'GDK_BACKEND', 'QT_QPA_PLATFORM', 'LIBGL_ALWAYS_SOFTWARE', 'WGPU_BACKEND']
for _ in range(60):
    result = subprocess.run(['pgrep', '-u', str(os.getuid()), '-x', 'cosmic-panel'],
                            capture_output=True, text=True)
    for pid in result.stdout.split():
        try:
            env = dict(item.split('=', 1) for item in (Path('/proc') / pid / 'environ')
                       .read_bytes().decode().split('\0') if '=' in item)
            if not env.get('WAYLAND_DISPLAY'):
                continue
            # Clear a previous X11 session's activation variables as well.
            env.setdefault('DISPLAY', '')
            env.setdefault('XAUTHORITY', '')
            # D-Bus cannot unset variables; clear a previous software profile.
            env.setdefault('LIBGL_ALWAYS_SOFTWARE', '0')
            subprocess.run(['dbus-update-activation-environment', '--systemd'] +
                           [f'{key}={env[key]}' for key in keys if key in env], env=env, check=True)
            raise SystemExit(0)
        except (OSError, ValueError, subprocess.CalledProcessError):
            pass
    time.sleep(1)
raise SystemExit('COSMIC did not publish its desktop environment within 60 seconds')
