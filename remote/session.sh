#!/bin/sh
set -eu
unset SESSION_MANAGER WAYLAND_DISPLAY
export XDG_RUNTIME_DIR="/run/user/$(id -u)"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
export COSMIC_BACKEND=winit WINIT_UNIX_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1
export GALLIUM_DRIVER=llvmpipe WGPU_BACKEND=gl
export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=COSMIC XDG_SESSION_DESKTOP=COSMIC
export PATH="$HOME/.config/subtract/remote/bin:$PATH"
export XDG_DATA_DIRS="/usr/share/subtract:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
export LANG="${LANG:-C.UTF-8}"
if locale -a | grep -qi '^en_US\.utf8$'; then
    export LANG=en_US.UTF-8 LC_ALL=en_US.UTF-8
fi
config="$HOME/.config/subtract/remote"
echo $$ > "$config/session.pid"
systemctl --user import-environment DISPLAY XAUTHORITY COSMIC_BACKEND LIBGL_ALWAYS_SOFTWARE WGPU_BACKEND XDG_DATA_DIRS
"$config/track-display.sh" &
python3 "$config/sync-environment.py" &
exec /usr/bin/start-cosmic --in-login-shell
