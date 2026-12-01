#!/bin/bash
# Capture the remote Wayland process identities before and after a client restart.
# Pass the native executable and, optionally, the container name.
set -euo pipefail

client=${1:?usage: verify-runtime.sh CLIENT_EXECUTABLE [CONTAINER]}
container=${2:-subtract-wayland-proof}

assert_absent() {
    local label=$1
    local pattern=$2
    local output=$3
    if grep -Eiq "$pattern" <<< "$output"; then
        printf 'Unexpected X11 component in %s\n' "$label" >&2
        exit 1
    fi
}

case $(uname -s) in
    Darwin)
        links=$(otool -L "$client")
        grep -q '/AppKit.framework/' <<< "$links"
        grep -q '/Metal.framework/' <<< "$links"
        ;;
    Linux)
        links=$(ldd "$client")
        ;;
    *)
        printf 'Unsupported native client platform\n' >&2
        exit 1
        ;;
esac
assert_absent 'native client linkage' 'libX11|libxcb|XQuartz|Xwayland' "$links"

inventory=$(docker exec "$container" dpkg-query -W -f '${binary:Package}\n')
assert_absent 'container packages' '^xwayland|^xserver|^libx11|^libxcb' "$inventory"

started=$(docker inspect --format '{{.Id}} {{.State.StartedAt}}' "$container")
processes=$(docker exec "$container" sh -eu -c '
    test ! -e /tmp/.X11-unix
    for command in Xwayland Xorg Xvfb; do
        if command -v "$command" >/dev/null; then
            printf "Unexpected executable %s\n" "$command" >&2
            exit 1
        fi
    done
    for proc in /proc/[0-9]*; do
        comm=$(cat "$proc/comm" 2>/dev/null) || continue
        case "$comm" in
            wayland-browser|wayland-demo)
                args=$(tr "\000" " " < "$proc/cmdline")
                printf "%s %s\n" "${proc##*/}" "$args"
                ;;
        esac
    done
')
grep -Eq '^[0-9]+ .*wayland-browser([[:space:]]|$)' <<< "$processes"
grep -Eq '^[0-9]+ .*wayland-demo notes([[:space:]]|$)' <<< "$processes"
grep -Eq '^[0-9]+ .*wayland-demo reference([[:space:]]|$)' <<< "$processes"

# Keep stdout stable so callers can compare the exact container and PIDs.
printf '%s\n%s\n' "$started" "$processes"
