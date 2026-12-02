#!/bin/sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
if [ "$#" -ne 2 ]; then
    printf '%s\n' 'Usage: build-app.sh NATIVE_WORKSPACE_APP NEW_PILOT_APP' >&2
    exit 2
fi
source_app=$1
output=$2
if [ ! -x "$source_app/Contents/MacOS/subtract-workspace" ] || [ -e "$output" ] || [ -L "$output" ]; then
    printf '%s\n' 'Use an existing native Subtract Workspace app and a new output path.' >&2
    exit 2
fi

scratch=$(mktemp -d "$(dirname -- "$output")/.subtract-tailcat-build.XXXXXX")
trap 'rm -rf "$scratch"' EXIT HUP INT TERM
app="$scratch/Subtract Team Pilot.app"
native_app="$app/Contents/Helpers/Subtract Workspace.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers" "$app/Contents/Resources"
ditto "$source_app" "$native_app"
cp "$source_app/Contents/Info.plist" "$app/Contents/Info.plist"

plutil -replace CFBundleExecutable -string subtract-cloud "$app/Contents/Info.plist"
plutil -replace CFBundleIdentifier -string com.subtractos.workspace.tailcat.device "$app/Contents/Info.plist"
plutil -replace CFBundleName -string 'Subtract Team Pilot' "$app/Contents/Info.plist"
plutil -replace CFBundleIdentifier -string com.subtractos.workspace.tailcat.device.session "$native_app/Contents/Info.plist"
xcrun --sdk macosx swiftc -O -target arm64-apple-macos14.0 -parse-as-library \
    "$root/WorkspaceLauncher.swift" "$root/WorkspaceKey.swift" -o "$app/Contents/MacOS/subtract-cloud"
(
    cd "$root/forwarder"
    CGO_ENABLED=0 GOOS=darwin GOARCH=arm64 go build -mod=readonly -trimpath -ldflags='-s -w' \
        -o "$app/Contents/MacOS/workspace-forwarder" .
)
cp "$root/forwarder/TAILCAT-LICENSE" "$app/Contents/Resources/TAILCAT-LICENSE"
codesign --force --sign - "$app/Contents/MacOS/workspace-forwarder"
codesign --force --sign - "$native_app"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
mv "$app" "$output"
printf '%s\n' "$output"
