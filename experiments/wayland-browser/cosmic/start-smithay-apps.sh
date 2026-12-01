#!/bin/sh
set -eu

# Smithay invokes the demo entrypoint for each of its default windows. Start
# the COSMIC applications together so they share the container's D-Bus session.
case "$1" in
    notes)
        # The compositor socket is absolute. Keep the desktop and D-Bus
        # settings services in the workspace's shared runtime directory.
        export XDG_RUNTIME_DIR="${SUBTRACT_SESSION_RUNTIME_DIR:-$XDG_RUNTIME_DIR}"
        dbus-update-activation-environment WAYLAND_DISPLAY XDG_RUNTIME_DIR
        exec /usr/local/bin/subtract-cosmic-components /tmp/subtract-cosmic-ready
        ;;
    reference|scene-editor) exit 0 ;;
    *) printf '%s\n' 'Unknown Smithay application argument.' >&2; exit 1 ;;
esac
