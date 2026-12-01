#!/bin/bash
set -euo pipefail

if [[ -z ${DBUS_SESSION_BUS_ADDRESS:-} ]]; then
    exec dbus-run-session -- "$0" "$@"
fi

ready=/tmp/subtract-cosmic-ready
rm -f "$ready"
export XDG_RUNTIME_DIR
XDG_RUNTIME_DIR=$(mktemp -d /tmp/subtract-cosmic.XXXXXX)
export SUBTRACT_SESSION_RUNTIME_DIR="$XDG_RUNTIME_DIR"
export LANG=C.UTF-8
export XDG_CURRENT_DESKTOP=COSMIC XDG_SESSION_DESKTOP=COSMIC XDG_SESSION_TYPE=wayland
export XDG_DATA_DIRS="/usr/share/subtract:/usr/local/share:/usr/share"
export XDG_CONFIG_HOME=/workspace/.config
export SUBTRACT_COLOR_SCHEME_FILE="$XDG_CONFIG_HOME/cosmic/com.system76.CosmicTheme.Mode/v1/is_dark"
export SUBTRACT_SERVER_DECORATIONS=1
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
dbus-update-activation-environment HOME XDG_CONFIG_HOME XDG_RUNTIME_DIR XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
if [[ "${SUBTRACT_LINUX_BROWSER:-0}" == 1 && "$SUBTRACT_COSMIC_MODE" != desktop ]]; then
    export BROWSER=/usr/local/bin/subtract-firefox
    export XDG_CONFIG_DIRS="/usr/local/share/subtract/browser-defaults:${XDG_CONFIG_DIRS:-/etc/xdg}"
    dbus-update-activation-environment BROWSER XDG_CONFIG_DIRS SUBTRACT_LINUX_BROWSER
fi
if command -v gsettings >/dev/null; then
    color_scheme=prefer-light
    if [[ $(cat "$SUBTRACT_COLOR_SCHEME_FILE") == true ]]; then
        color_scheme=prefer-dark
    fi
    gsettings set org.gnome.desktop.interface color-scheme "$color_scheme"
    if [[ "$SUBTRACT_COSMIC_MODE" != desktop ]]; then
        gsettings set org.gnome.desktop.wm.preferences button-layout ':'
    fi
    export SUBTRACT_SYNC_GTK_SCHEME=1
fi

if [[ "$SUBTRACT_COSMIC_MODE" != desktop ]]; then
    export SUBTRACT_HEADER_INSET=80
    export SUBTRACT_HOST_GLASS=1
    /usr/local/bin/subtract-update-window-translucency "$XDG_CONFIG_HOME"
    # These profiles use the Subtract themes installed in this image. Migrate
    # the previous defaults while preserving manually selected icon themes.
    for mode in Light Dark; do
        previous_theme="\"MacTahoe-Glass-$mode\""
        for component in "$mode" "$mode.Builder"; do
            setting="$XDG_CONFIG_HOME/cosmic/com.system76.CosmicTheme.$component/v2/icon_theme"
            if [[ -f "$setting" && $(cat "$setting") == "$previous_theme" ]]; then
                printf '"Subtract-Glass-%s"\n' "$mode" > "$setting"
            fi
        done
    done
    dbus-update-activation-environment SUBTRACT_HEADER_INSET SUBTRACT_HOST_GLASS
fi

relay=
components=
appearance=
proxy=
cleanup() {
    for pid in "$components" "$proxy" "$appearance" "$relay"; do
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
    export SUBTRACT_WINDOW_CONTROLS_FILE=/app/web/workspace-assets/window-controls.json
    if [[ -r /app/web/workspace-assets/integrated-headers.json ]]; then
        export SUBTRACT_INTEGRATED_HEADERS_FILE=/app/web/workspace-assets/integrated-headers.json
    fi
    /usr/local/bin/wayland-browser &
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
wlandr --profile session --xwayland off --host 127.0.0.1 --port 8081 \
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
dbus-update-activation-environment WAYLAND_DISPLAY

/usr/local/bin/subtract-appearance &
appearance=$!
nginx -c /etc/subtract/appearance-proxy.conf -g 'daemon off;' &
proxy=$!
/usr/local/bin/subtract-cosmic-components "$ready" &
components=$!
wait -n "$relay" "$components" "$appearance" "$proxy"
