#!/usr/bin/env python3
"""Keep COSMIC's scale in sync with the native Wayland host's output."""
import json
import os
from pathlib import Path
import subprocess
import time


def active_geometry(outputs):
    for output in outputs:
        mode = output.get('current_mode') or {}
        width, height = mode.get('width', 0), mode.get('height', 0)
        if output.get('active') and 320 <= width <= 8192 and 240 <= height <= 8192:
            return width, height
    return None


def main():
    last = None
    config = Path(__file__).parent
    while True:
        if not Path(os.environ['SUBTRACT_HOST_SWAYSOCK']).exists():
            return
        try:
            result = subprocess.run(['swaymsg', '-s', os.environ['SUBTRACT_HOST_SWAYSOCK'],
                                     '-t', 'get_outputs', '-r'], check=True,
                                    capture_output=True, text=True, timeout=5)
            geometry = active_geometry(json.loads(result.stdout))
            scale = (config / 'scale').read_text().strip()
            pids = subprocess.run(['pgrep', '-u', str(os.getuid()), '-x', 'cosmic-panel'],
                                  capture_output=True, text=True).stdout.split()
            state = (geometry, scale, tuple(pids))
            if geometry and pids and state != last:
                applied = subprocess.run(['python3', str(config / 'apply-scale.py'),
                                          *map(str, geometry)], timeout=10)
                if applied.returncode == 0:
                    if last is None:
                        # Prime the nested window through native Wayland IPC.
                        for command in ('[title="^Smithay$"] focus',
                                        'seat seat0 cursor set 16 16',
                                        'seat seat0 cursor set 17 16'):
                            subprocess.run(['swaymsg', '-s', os.environ['SUBTRACT_HOST_SWAYSOCK'], command],
                                           capture_output=True, timeout=5)
                            time.sleep(0.1)
                    last = state
        except (OSError, ValueError, KeyError, subprocess.SubprocessError):
            pass
        time.sleep(1)


if __name__ == '__main__':
    main()
