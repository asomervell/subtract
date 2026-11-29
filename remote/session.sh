#!/bin/sh
set -eu
unset SESSION_MANAGER WAYLAND_DISPLAY DISPLAY XAUTHORITY
export XDG_RUNTIME_DIR="/run/user/$(id -u)"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
export WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1
export XDG_SESSION_TYPE=wayland
export LANG=C.UTF-8
if locale -a | grep -qi '^en_US\.utf8$'; then
    export LANG=en_US.UTF-8 LC_ALL=en_US.UTF-8
fi
config="$HOME/.config/subtract/remote"
printf '%s\n' "${XDG_SESSION_ID:-}" > "$config/host-session-id"
set -- /usr/bin/sway --config "$config/host.conf"
# Sway 1.11 rejects NVIDIA's driver without an explicit opt-in.
if [ -f "$config/renderer" ] && [ "$(cat "$config/renderer")" = gpu ]; then
    set -- "$@" --unsupported-gpu
fi
exec python3 "$config/render-environment.py" host "$@"
