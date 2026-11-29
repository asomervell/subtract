#!/bin/sh
# A VNC resize changes the outer X screen, not the nested COSMIC output.
last=''
while size=$(xdotool getdisplaygeometry 2>/dev/null); do
    window=$(xdotool search --class '^cosmic-comp$' 2>/dev/null | head -n 1)
    scale=$(cat "$(dirname "$0")/scale" 2>/dev/null || echo 1)
    if [ -n "$window" ] && [ "$window:$size:$scale" != "$last" ]; then
        set -- $size
        if xdotool windowsize "$window" "$1" "$2" windowmove "$window" 0 0 &&
            python3 "$(dirname "$0")/apply-scale.py" "$1" "$2"; then
            last="$window:$size:$scale"
        fi
    fi
    sleep 1
done
