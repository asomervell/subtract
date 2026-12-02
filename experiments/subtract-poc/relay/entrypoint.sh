#!/usr/bin/env bash
set -euo pipefail
umask 077

: "${DATABASE_URL:?DATABASE_URL is required}"
: "${RELAY_HOST:?RELAY_HOST is required}"
if [[ ! "$RELAY_HOST" =~ ^([a-z0-9]([a-z0-9-]*[a-z0-9])?\.)+[a-z0-9]([a-z0-9-]*[a-z0-9])?$ ]]; then
    echo 'RELAY_HOST must be a hostname' >&2
    exit 1
fi

mkdir -p /var/lib/derper/certs
/usr/local/bin/relay-admission &
admission_pid=$!
unset DATABASE_URL

/usr/local/bin/derper \
    -a=:443 \
    -hostname="$RELAY_HOST" \
    -c=/var/lib/derper/derper.key \
    -certmode=letsencrypt \
    -certdir=/var/lib/derper/certs \
    -http-port=-1 \
    -stun-port=3478 \
    -verify-client-url=http://127.0.0.1:9765/admit \
    -verify-client-url-fail-open=false \
    -accept-connection-limit=10 \
    -accept-connection-burst=20 &
derper_pid=$!

trap 'kill "$admission_pid" "$derper_pid" 2>/dev/null || true; wait "$admission_pid" "$derper_pid" 2>/dev/null || true' EXIT
trap 'exit 0' TERM INT
# Either process stopping takes down the pair, including all open connections.
wait -n "$admission_pid" "$derper_pid"
exit 1
