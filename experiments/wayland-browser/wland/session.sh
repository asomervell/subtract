#!/bin/sh
set -eu

cd /workspace
if [ ! -w . ]; then
    printf '%s\n' 'Workspace directory /workspace must be writable by UID and GID 10001.' >&2
    exit 1
fi

export XDG_RUNTIME_DIR
XDG_RUNTIME_DIR=$(mktemp -d /tmp/subtract-wland.XXXXXX)
export WAYLAND_DISPLAY=wayland-0
unset DISPLAY

relay=
editor=
terminal=
cleanup() {
    for process in "$terminal" "$editor" "$relay"; do
        if [ -n "$process" ]; then
            kill "$process" 2>/dev/null || true
        fi
    done
    for process in "$terminal" "$editor" "$relay"; do
        if [ -n "$process" ]; then
            wait "$process" 2>/dev/null || true
        fi
    done
    rm -r "$XDG_RUNTIME_DIR"
}
trap cleanup EXIT
trap 'exit 0' INT TERM

wlandr --profile session --xwayland off --host 0.0.0.0 --port 8080 \
    --display "$WAYLAND_DISPLAY" --web-root /app/web &
relay=$!

attempt=0
until [ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]; do
    attempt=$((attempt + 1))
    if [ "$attempt" -ge 100 ] || ! kill -0 "$relay" 2>/dev/null; then
        printf '%s\n' 'Wland did not open its Wayland socket.' >&2
        exit 1
    fi
    sleep 0.1
done

wayland-demo scene-editor &
editor=$!
foot --title=Terminal --app-id=com.subtractos.Terminal /bin/sh &
terminal=$!

printf '%s\n' 'Started Editor and Terminal in /workspace.'
wait "$relay"
