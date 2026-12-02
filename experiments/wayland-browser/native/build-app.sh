#!/bin/sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
repository=$(CDPATH='' cd -- "$root/../../.." && pwd)
target="$root/target"
bundle="$target/Subtract Workspace.app"
icon_origin=${SUBTRACT_DOCK_ICON_ORIGIN:-}

if [ -n "$icon_origin" ]; then
    case "$icon_origin" in
        http://127.0.0.1:*|http://localhost:*) icon_port=${icon_origin##*:} ;;
        *) icon_port= ;;
    esac
    case "$icon_port" in
        ''|*[!0-9]*)
            printf '%s\n' 'SUBTRACT_DOCK_ICON_ORIGIN must be a loopback HTTP origin with a port' >&2
            exit 1 ;;
    esac
fi

cargo build --manifest-path "$root/Cargo.toml" --target-dir "$target" --locked --release
mkdir -p "$bundle/Contents/MacOS"
cp "$root/Info.plist" "$bundle/Contents/Info.plist"
cp "$target/release/subtract-workspace" "$bundle/Contents/MacOS/subtract-workspace"

# COSMIC serves the same icon files to its browser dock. Package just these small assets.
icons="$bundle/Contents/Resources/DockIcons"
mkdir -p "$icons/light" "$icons/dark"
scratch=$(mktemp -d "$target/dock-icons.XXXXXX")
trap 'rm -rf "$scratch"' EXIT HUP INT TERM
PYTHONDONTWRITEBYTECODE=1 python3 - "$repository/scripts" "$scratch" <<'PY'
import sys
from pathlib import Path

sys.path.insert(0, sys.argv[1])
from build_branding import svg_distributor_emblem
from build_icons import generate_all_icon_themes

scratch = Path(sys.argv[2])
generate_all_icon_themes(scratch / "fallback")
(scratch / "Subtract.svg").write_text(svg_distributor_emblem(size=1024), encoding="utf-8")
PY

iconset="$scratch/Subtract.iconset"
mkdir "$iconset"
sips -s format png "$scratch/Subtract.svg" --out "$scratch/Subtract.png" >/dev/null
for size in 16 32 128 256 512; do
    retina=$((size * 2))
    sips -z "$size" "$size" "$scratch/Subtract.png" --out "$iconset/icon_${size}x${size}.png" >/dev/null
    sips -z "$retina" "$retina" "$scratch/Subtract.png" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil --convert icns --output "$bundle/Contents/Resources/Subtract.icns" "$iconset"

render_icon() {
    [ -f "$1" ] && sips -s format png -z 96 96 "$1" --out "$scratch/icon.png" >/dev/null 2>&1
}

package_icon() {
    asset=$1
    output=$2
    fallback=${3:-}
    downloaded="$scratch/$(basename -- "$asset")"
    if [ -n "$icon_origin" ] && curl -q -fs --noproxy '*' --max-time 4 --max-filesize 131072 \
        "$icon_origin/workspace-assets/icons/$asset" -o "$downloaded" && render_icon "$downloaded"; then
        mv "$scratch/icon.png" "$icons/$output"
    elif render_icon "$fallback"; then
        mv "$scratch/icon.png" "$icons/$output"
    else
        rm -f "$icons/$output"
    fi
}

for app in CosmicEdit CosmicFiles CosmicTerm; do
    filename="com.system76.$app"
    package_icon "light/$filename.svg" "light/$filename.png" \
        "$scratch/fallback/Subtract-Glass-Light/scalable/apps/$filename.svg"
    package_icon "dark/$filename.svg" "dark/$filename.png" \
        "$scratch/fallback/Subtract-Glass-Dark/scalable/apps/$filename.svg"
done
package_icon grok-bot.png grok-bot.png
package_icon oh-my-pi.svg oh-my-pi.png
package_icon firefox-esr.png firefox-esr.png

codesign --force --sign - "$bundle"
printf '%s\n' "$bundle"
