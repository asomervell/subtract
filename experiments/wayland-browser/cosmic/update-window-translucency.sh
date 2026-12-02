#!/bin/sh
set -eu

config=${1:-${XDG_CONFIG_HOME:-$HOME/.config}}

migrate_key() (
    theme="$config/cosmic/com.system76.CosmicTheme.$1/v2"
    path="$theme/$2"
    line=$3
    previous=$4
    current=$5
    [ -f "$path" ] && [ ! -L "$path" ] || exit 0
    [ "$(sed -n "${line}p" "$path")" = "$previous" ] || exit 0

    scratch=$(mktemp -d "$theme/.subtract-translucency.XXXXXX")
    trap 'rm -f "$scratch/original" "$scratch/updated"; rmdir "$scratch"' EXIT
    trap 'exit 1' HUP INT TERM
    cp -p "$path" "$scratch/original"
    [ "$(sed -n "${line}p" "$scratch/original")" = "$previous" ] || exit 0
    cp -p "$scratch/original" "$scratch/updated"
    sed "${line}c\\
$current" \
        "$scratch/original" > "$scratch/updated"

    # Replacing this key atomically lets running COSMIC applications reload it.
    if ! cmp -s "$scratch/original" "$scratch/updated" &&
        [ ! -L "$path" ] && cmp -s "$path" "$scratch/original"; then
        mv -f "$scratch/updated" "$path"
    fi
)

while read -r mode field base; do
    migrate_key "$mode" "$field" 2 "    base: \"#$base\"," "    base: \"#${base%??}F2\","
done <<'BASES'
Light transparent_background F7F6F285
Light transparent_primary FCFCFACC
Light transparent_secondary F0EFE9DE
Dark transparent_background 14141385
Dark transparent_primary 1A1A19CC
Dark transparent_secondary 232321DE
BASES

for mode in Light Dark Light.Builder Dark.Builder; do
    # Terminal reads the High2 opacity independently of the background color.
    migrate_key "$mode" alpha_map 11 '    high_2: 0.69231,' '    high_2: 0.94902,'
done
