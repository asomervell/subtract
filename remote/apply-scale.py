#!/usr/bin/env python3
"""Apply COSMIC scaling after the native Wayland host changes size."""
import os
from pathlib import Path
import subprocess
import sys

width, height = map(int, sys.argv[1:3])
scale_file = Path(__file__).with_name('scale')
scale = float(scale_file.read_text().strip()) if scale_file.exists() else 1
if scale not in (1, 1.25, 1.5, 1.75, 2) or not (32 <= width <= 8192 and 32 <= height <= 8192):
    raise SystemExit('Invalid display geometry or scale')
result = subprocess.run(['pgrep', '-u', str(os.getuid()), '-x', 'cosmic-panel'], capture_output=True, text=True)
for pid in result.stdout.split():
    try:
        env = dict(item.split('=', 1) for item in (Path('/proc') / pid / 'environ')
                   .read_bytes().decode().split('\0') if '=' in item)
        if not env.get('WAYLAND_DISPLAY'):
            continue
        result = subprocess.run(['cosmic-randr', 'mode', 'WINIT-0', str(width), str(height), '--scale', str(scale)], env=env)
        raise SystemExit(result.returncode)
    except (OSError, ValueError):
        continue
raise SystemExit(1)
