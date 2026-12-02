#!/bin/sh
set -eu
name=$1
case "$name" in
    ''|-*|*-|*[!a-z0-9-]*) exit 2 ;;
esac
runtime="/run/subtract-tailcat-$name"
install -m 0400 -o "$(stat -c %u "$runtime")" -g "$(stat -c %g "$runtime")" \
    "/etc/subtract/workspaces/$name/server.private.json" "$runtime/server.private.json"
