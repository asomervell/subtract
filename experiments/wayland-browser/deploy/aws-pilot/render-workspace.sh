#!/bin/sh
set -eu

default_image=docker.io/library/subtract-aws-cosmic-native:dfa12b9
if [ "$#" -lt 1 ] || [ "$#" -gt 2 ]; then
    printf 'Usage: %s WORKSPACE_SLUG [IMAGE_REF]\n' "$0" >&2
    exit 2
fi

slug=$1
case "$slug" in
    ''|-*|*-|*[!a-z0-9-]*)
        printf '%s\n' 'Use lowercase alphanumeric characters and internal hyphens in the workspace slug.' >&2
        exit 2
        ;;
esac
if [ "${#slug}" -gt 54 ]; then
    printf '%s\n' 'Use a workspace slug of at most 54 characters.' >&2
    exit 2
fi

image=${2-$default_image}
case "$image" in
    ''|*[!a-zA-Z0-9./:@_-]*)
        printf '%s\n' 'Pass a valid container image reference.' >&2
        exit 2
        ;;
esac

manifest="$(dirname "$0")/workspace.yaml"
sed -e "s|subtract-pilot|subtract-$slug|g" -e "s|$default_image|$image|g" "$manifest"
