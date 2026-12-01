#!/bin/sh
set -eu

if [ "${SUBTRACT_LINUX_BROWSER:-0}" != 1 ]; then
    printf '%s\n' 'Enable SUBTRACT_LINUX_BROWSER to use the session browser.' >&2
    exit 1
fi

unset DISPLAY XAUTHORITY
export GDK_BACKEND=wayland MOZ_ENABLE_WAYLAND=1
profile="$XDG_CONFIG_HOME/subtract-firefox"
install -d -m 700 "$profile"
exec /usr/bin/firefox-esr --profile "$profile" "$@"
