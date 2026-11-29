#!/usr/bin/env python3
"""Select an explicit software or GPU renderer before starting the remote host."""
import os
from pathlib import Path
import stat
import sys


def renderer_environment(config, inherited, role):
    env = dict(inherited)
    path = config / 'renderer'
    renderer = path.read_text().strip() if path.exists() else 'software'
    if renderer == 'software':
        env.update(WLR_RENDERER='pixman', LIBGL_ALWAYS_SOFTWARE='1',
                   GALLIUM_DRIVER='llvmpipe')
        env.pop('WLR_RENDER_DRM_DEVICE', None)
    elif renderer == 'gpu':
        node = (config / 'render-node').read_text().strip()
        device = Path(node)
        if (device.parent != Path('/dev/dri') or not device.name.startswith('renderD')
                or not stat.S_ISCHR(device.stat().st_mode)
                or not os.access(device, os.R_OK | os.W_OK)):
            raise ValueError('GPU mode requires an accessible /dev/dri/renderD* device')
        for key in ('LIBGL_ALWAYS_SOFTWARE', 'GALLIUM_DRIVER', 'MESA_LOADER_DRIVER_OVERRIDE'):
            env.pop(key, None)
        env.update(WLR_RENDERER='gles2', WLR_RENDER_DRM_DEVICE=node,
                   WLR_RENDERER_ALLOW_SOFTWARE='0')
    else:
        raise ValueError('Unknown remote renderer: ' + renderer)
    env['SUBTRACT_RENDERER'] = renderer
    if role == 'desktop':
        env['SUBTRACT_DESKTOP_RENDER_READY'] = '1'
    return env


def main():
    if len(sys.argv) < 3 or sys.argv[1] not in ('host', 'desktop'):
        raise SystemExit('Usage: render-environment.py host|desktop COMMAND [ARG...]')
    config = Path(__file__).resolve().parent
    try:
        env = renderer_environment(config, os.environ, sys.argv[1])
    except (OSError, ValueError) as error:
        raise SystemExit(f'Remote renderer unavailable: {error}')
    print('Subtract remote renderer: ' + env['SUBTRACT_RENDERER'], file=sys.stderr, flush=True)
    os.execvpe(sys.argv[2], sys.argv[2:], env)


if __name__ == '__main__':
    main()
