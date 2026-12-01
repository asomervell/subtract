#!/bin/bash
set -euo pipefail

ready=$1
children=()
cleanup() {
    if (( ${#children[@]} )); then
        kill "${children[@]}" 2>/dev/null || true
        wait "${children[@]}" 2>/dev/null || true
    fi
}
trap cleanup EXIT
trap 'exit 0' INT TERM

launch() {
    "$@" &
    children+=("$!")
}

if [[ "$SUBTRACT_COSMIC_MODE" == desktop ]]; then
    export COSMIC_BACKEND=winit
    launch cosmic-comp
    compositor=$!
    for ((attempt = 0; attempt < 100; attempt++)); do
        [[ -S "$XDG_RUNTIME_DIR/wayland-1" ]] && break
        kill -0 "$compositor"
        sleep 0.1
    done
    if [[ ! -S "$XDG_RUNTIME_DIR/wayland-1" ]]; then
        printf '%s\n' 'COSMIC did not open its nested Wayland socket.' >&2
        exit 1
    fi
    WAYLAND_DISPLAY=wayland-1
    dbus-update-activation-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP
    # There is no OS login manager in this container. Start its desktop shell
    # directly in the private session, the same way as other display clients.
    for component in cosmic-settings-daemon cosmic-bg cosmic-notifications \
        cosmic-panel cosmic-app-library cosmic-launcher cosmic-workspaces cosmic-osd; do
        launch "$component"
    done
fi

case "$WAYLAND_DISPLAY" in
    /*) socket=$WAYLAND_DISPLAY ;;
    *) socket=$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY ;;
esac

if [[ ! -e /workspace/notes.md ]]; then
    ( set -o noclobber; printf '# Workspace notes\n' > /workspace/notes.md ) || test -f /workspace/notes.md
fi
launch cosmic-edit /workspace/notes.md
launch cosmic-files /workspace
launch cosmic-term --working-directory=/workspace
launch /usr/local/bin/subtract-grok-bot
launch /usr/local/bin/subtract-oh-my-pi

printf '%s\n' "$socket" > "$ready"
if [[ "$SUBTRACT_COSMIC_MODE" == desktop ]]; then
    wait "$compositor"
else
    wait
fi
