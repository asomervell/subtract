#!/bin/sh
set -eu

unset DISPLAY XAUTHORITY
umask 077
mkdir -p "$XDG_CONFIG_HOME/omp"
exec foot --title='Oh My Pi' --app-id=com.subtractos.OhMyPi --override=main.locked-title=yes \
    --working-directory=/workspace --hold /usr/local/bin/omp
