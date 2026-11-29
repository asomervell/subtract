#!/bin/sh
# Used only for the dedicated remote desktop account configured by subtract-remote.
pid=$(cat "$HOME/.config/subtract/remote/session.pid" 2>/dev/null || true)
busctl --user call com.system76.CosmicSession /com/system76/CosmicSession \
    com.system76.CosmicSession Exit 2>/dev/null || true
case "$pid" in
    ''|*[!0-9]*) ;;
    *)
        for attempt in $(seq 1 10); do
            kill -0 "$pid" 2>/dev/null || break
            sleep 1
        done
        if [ "$(ps -p "$pid" -o comm= 2>/dev/null)" = cosmic-session ]; then
            kill -KILL "$pid" 2>/dev/null || true
        fi
        ;;
esac
systemctl --user stop 'cosmic-*.scope' 2>/dev/null || true
tigervncserver -kill :1 2>/dev/null || true
