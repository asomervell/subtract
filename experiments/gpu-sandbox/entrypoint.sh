#!/bin/bash
# Independent home, process namespace, Wayland sockets and authentication per sandbox.
set -euo pipefail
export HOME=/home/ubuntu XDG_RUNTIME_DIR=/run/user/1000
export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus
export SHELL=/bin/bash
install -d -m 0755 /run/dbus
install -d -o ubuntu -g ubuntu -m 0700 "$XDG_RUNTIME_DIR"
dbus-uuidgen --ensure=/etc/machine-id
dbus-daemon --system --fork --nopidfile
if [[ -e /dev/dri/renderD128 ]]; then
  device_gid=$(stat -c %g /dev/dri/renderD128)
  group_name=$(getent group "$device_gid" | cut -d: -f1)
  if [[ -z "$group_name" ]]; then
    group_name=gpu-render
    groupadd -g "$device_gid" "$group_name"
  fi
  usermod -aG "$group_name" ubuntu
fi
runuser -u ubuntu -- dbus-daemon --session --fork --address="$DBUS_SESSION_BUS_ADDRESS"
runuser -u ubuntu -- python3 - <<'PY'
import importlib.machinery
import importlib.util
import os
from pathlib import Path
import re
import secrets
import shutil
import string

loader = importlib.machinery.SourceFileLoader('remote', '/usr/bin/subtract-remote')
spec = importlib.util.spec_from_loader(loader.name, loader)
remote = importlib.util.module_from_spec(spec)
loader.exec_module(remote)
config = Path.home() / '.config/subtract/remote'
config.mkdir(parents=True, exist_ok=True, mode=0o700)
geometry = os.environ.get('SUBTRACT_GEOMETRY', '3024x1986')
match = re.fullmatch(r'(\d{3,4})x(\d{3,4})', geometry)
if not match or not (320 <= int(match[1]) <= 8192 and 240 <= int(match[2]) <= 8192):
    raise SystemExit('Invalid sandbox geometry')
scale = float(os.environ.get('SUBTRACT_SCALE', '2'))
fps = int(os.environ.get('SUBTRACT_FPS', '60'))
renderer = os.environ.get('SUBTRACT_RENDERER', 'software')
if scale not in (1, 1.25, 1.5, 1.75, 2) or fps not in (15, 24, 30, 60) or renderer not in ('software', 'gpu'):
    raise SystemExit('Invalid sandbox render profile')
for source in Path('/usr/share/subtract/remote').iterdir():
    if source.suffix in ('.sh', '.py'):
        destination = config / source.name
        shutil.copy2(source, destination)
        destination.chmod(0o700)
password_file = config / 'credentials.txt'
if password_file.exists():
    password = password_file.read_text().removeprefix('VNC password: ').strip()
else:
    password = ''.join(secrets.choice(string.ascii_letters + string.digits) for _ in range(8))
if not re.fullmatch('[A-Za-z0-9]{8}', password):
    raise SystemExit('Invalid sandbox password')
remote.private_write(password_file, 'VNC password: ' + password + '\n')
remote.private_write(config / 'wayvnc.conf', 'address=0.0.0.0\nport=5901\nenable_auth=true\nusername=ubuntu\npassword=' + password + '\nrelax_encryption=true\nallow_broken_crypto=true\n')
remote.private_write(config / 'host.conf', remote.host_config(config, *geometry.split('x'), fps))
for name, value in [('fps', fps), ('scale', scale), ('renderer', renderer), ('render-node', '/dev/dri/renderD128')]:
    remote.private_write(config / name, str(value) + '\n')
(config / 'bin').mkdir(exist_ok=True, mode=0o700)
launcher = config / 'bin/cosmic-launcher'
launcher.write_text('#!/bin/sh\n' + ('export ICED_BACKEND=tiny-skia\n' if renderer == 'software' else '')
                    + 'exec /usr/bin/cosmic-launcher "$@"\n')
launcher.chmod(0o700)
# This dedicated remote sandbox authenticates at VNC. Without logind, COSMIC's
# locker locks immediately and cannot authenticate a normal desktop login.
# Keep the session manager's child alive without starting a local lock surface.
locker = config / 'bin/cosmic-greeter'
locker.write_text('#!/bin/sh\nexec /usr/bin/sleep infinity\n')
locker.chmod(0o700)
idle = Path.home() / '.config/cosmic/com.system76.CosmicIdle/v1'
idle.mkdir(parents=True, exist_ok=True)
for name in ('screen_off_time', 'suspend_on_ac_time', 'suspend_on_battery_time'):
    (idle / name).write_text('None\n')
remote.add_shortcut(Path.home())
print('Sandbox initialized:', geometry, 'scale', scale, 'renderer', renderer, flush=True)
PY
exec runuser -u ubuntu -- /home/ubuntu/.config/subtract/remote/session.sh
