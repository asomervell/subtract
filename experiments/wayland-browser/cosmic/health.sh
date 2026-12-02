#!/bin/sh
set -eu

test -S "$(cat /tmp/subtract-cosmic-ready)"
path=/
if [ "$SUBTRACT_COSMIC_MODE" = native ]; then
    path=/healthz
fi
curl --noproxy '*' --fail --silent --show-error --max-time 2 "http://127.0.0.1:8080$path" -o /dev/null
