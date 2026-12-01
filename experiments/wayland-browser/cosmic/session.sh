#!/bin/bash
set -euo pipefail

ready=/tmp/subtract-cosmic-ready
rm -f "$ready"
export XDG_RUNTIME_DIR
XDG_RUNTIME_DIR=$(mktemp -d /tmp/subtract-cosmic.XXXXXX)
export LANG=C.UTF-8
export XDG_CURRENT_DESKTOP=COSMIC XDG_SESSION_DESKTOP=COSMIC XDG_SESSION_TYPE=wayland
export XDG_DATA_DIRS="/usr/share/subtract:/usr/local/share:/usr/share"
export XDG_CONFIG_HOME=/workspace/.config
export WINIT_UNIX_BACKEND=wayland GDK_BACKEND=wayland QT_QPA_PLATFORM=wayland
export COSMIC_DISABLE_XWAYLAND=1
export ICED_BACKEND=tiny-skia WGPU_BACKEND=gl LIBGL_ALWAYS_SOFTWARE=1 GALLIUM_DRIVER=llvmpipe
unset DISPLAY XAUTHORITY

if [[ ! -d "$XDG_CONFIG_HOME/cosmic" ]]; then
    mkdir -p "$XDG_CONFIG_HOME/cosmic"
    cp -R /usr/share/subtract/cosmic/. "$XDG_CONFIG_HOME/cosmic/"
    if [[ -x /usr/local/libexec/subtract-disable-remote-blur ]]; then
        /usr/local/libexec/subtract-disable-remote-blur
    fi
fi

relay=
components=
cleanup() {
    for pid in "$components" "$relay"; do
        if [[ -n "$pid" ]]; then
            kill "$pid" 2>/dev/null || true
            wait "$pid" 2>/dev/null || true
        fi
    done
    rm -f "$ready"
    rm -r "$XDG_RUNTIME_DIR"
}
trap cleanup EXIT
trap 'exit 0' INT TERM

if [[ "$SUBTRACT_COSMIC_MODE" == native ]]; then
    dbus-run-session -- /usr/local/bin/wayland-browser &
    relay=$!
    wait "$relay"
    exit
fi

options=()
export WAYLAND_DISPLAY=wayland-0
case "$SUBTRACT_COSMIC_MODE" in
    apps) ;;
    desktop)
        # The nested compositor owns scaling and needs a scale-1 outer surface.
        options+=(--lodpi)
        WAYLAND_DISPLAY=wayland-0-lodpi
        ;;
    *) printf '%s\n' 'Unknown COSMIC workspace mode.' >&2; exit 1 ;;
esac
wlandr --profile session --xwayland off --host 0.0.0.0 --port 8080 \
    --display wayland-0 --web-root /app/web "${options[@]}" &
relay=$!
for ((attempt = 0; attempt < 100; attempt++)); do
    [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]] && break
    kill -0 "$relay"
    sleep 0.1
done
if [[ ! -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]]; then
    printf '%s\n' 'Wland did not open its Wayland socket.' >&2
    exit 1
fi

dbus-run-session -- /usr/local/bin/subtract-cosmic-components "$ready" &
components=$!
wait -n "$relay" "$components"
