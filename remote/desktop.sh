#!/bin/sh
# Launched by the headless Wayland host, with its WAYLAND_DISPLAY and SWAYSOCK.
set -eu
config="$HOME/.config/subtract/remote"
if [ "${SUBTRACT_DESKTOP_RENDER_READY:-}" != 1 ]; then
    exec python3 "$config/render-environment.py" desktop "$config/desktop.sh"
fi
python3 "$config/configure-theme.py"
export SUBTRACT_HOST_SWAYSOCK="$SWAYSOCK"
export DISPLAY= XAUTHORITY= COSMIC_BACKEND=winit WINIT_UNIX_BACKEND=wayland
export COSMIC_DISABLE_XWAYLAND=1 WGPU_BACKEND=gl
export XDG_CURRENT_DESKTOP=COSMIC XDG_SESSION_DESKTOP=COSMIC XDG_SESSION_TYPE=wayland
export GDK_BACKEND=wayland QT_QPA_PLATFORM=wayland
export PATH="$config/bin:$PATH"
export XDG_DATA_DIRS="/usr/share/subtract:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
export LANG=C.UTF-8
if locale -a | grep -qi '^en_US\.utf8$'; then
    export LANG=en_US.UTF-8 LC_ALL=en_US.UTF-8
fi
fps=$(cat "$config/fps")
# Create the native virtual input devices before COSMIC maps its first window.
set -- --config "$config/wayvnc.conf" --max-fps "$fps"
if [ "${SUBTRACT_RENDERER:-software}" = gpu ]; then
    set -- "$@" --gpu
fi
/opt/subtract/wayvnc/bin/wayvnc "$@" &
vnc_pid=$!
tracker_pid=
sync_pid=
cleanup() {
    kill "$vnc_pid" 2>/dev/null || true
    [ -z "$tracker_pid" ] || kill "$tracker_pid" 2>/dev/null || true
    [ -z "$sync_pid" ] || kill "$sync_pid" 2>/dev/null || true
    swaymsg -s "$SUBTRACT_HOST_SWAYSOCK" exit >/dev/null 2>&1 || true
}
trap cleanup EXIT
sleep 1
kill -0 "$vnc_pid"
python3 "$config/track-display.py" &
tracker_pid=$!
python3 "$config/sync-environment.py" &
sync_pid=$!
/usr/bin/start-cosmic --in-login-shell &
cosmic_pid=$!
echo "$cosmic_pid" > "$config/session.pid"
wait "$cosmic_pid"
