#!/bin/sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
target="$root/target"
bundle="$target/Subtract Workspace.app"

cargo build --manifest-path "$root/Cargo.toml" --target-dir "$target" --locked --release
mkdir -p "$bundle/Contents/MacOS"
cp "$root/Info.plist" "$bundle/Contents/Info.plist"
cp "$target/release/subtract-workspace" "$bundle/Contents/MacOS/subtract-workspace"
codesign --force --sign - "$bundle"
printf '%s\n' "$bundle"
