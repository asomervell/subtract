#!/bin/sh
set -eu

unset DISPLAY XAUTHORITY
exec /usr/bin/grok-bot --ozone-platform=wayland --disable-gpu --disable-setuid-sandbox "$@"
