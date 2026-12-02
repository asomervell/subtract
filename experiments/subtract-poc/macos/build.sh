#!/bin/bash
set -euo pipefail

if [[ $# != 1 ]]; then
    echo "Usage: $0 OUTPUT_DIRECTORY" >&2
    exit 2
fi
root=$(cd "$(dirname "$0")/../../.." && pwd)
mkdir -p "$1"
destination=$(cd "$1" && pwd)
archive="$destination/Subtract-Team-Pilot.zip"
if [[ -e "$archive" ]]; then
    echo "Choose a new output directory." >&2
    exit 2
fi

identity=${SUBTRACT_DEVELOPER_ID:?Set SUBTRACT_DEVELOPER_ID to the Developer ID Application signing identity}
notary=${SUBTRACT_NOTARY_PROFILE:?Set SUBTRACT_NOTARY_PROFILE to the notarytool Keychain profile}
source="$root/experiments/wayland-browser/native"
scratch=$(mktemp -d "$destination/.subtract-mac.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
app="$scratch/Subtract Team Pilot.app"
library="$app/Contents/Frameworks/libsubtract_workspace.dylib"

"$source/build-app.sh"
SUBTRACT_POC_CLIENT=1 "$source/tailcat-pilot/build-app.sh" "$source/target/Subtract Workspace.app" "$app"
codesign --force --timestamp --options runtime --sign "$identity" "$library"
codesign --force --timestamp --options runtime --sign "$identity" "$app/Contents/MacOS/workspace-forwarder"
codesign --force --timestamp --options runtime --sign "$identity" "$app"
codesign --verify --deep --strict "$app"
ditto -c -k --keepParent "$app" "$scratch/notarize.zip"
xcrun notarytool submit "$scratch/notarize.zip" --keychain-profile "$notary" --wait
xcrun stapler staple "$app"
xcrun stapler validate "$app"
spctl --assess --type execute "$app"
ditto -c -k --keepParent "$app" "$scratch/Subtract-Team-Pilot.zip"
mv "$scratch/Subtract-Team-Pilot.zip" "$archive"
shasum -a 256 "$archive"
