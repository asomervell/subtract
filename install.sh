#!/usr/bin/env bash
set -euo pipefail

# One-command installer for Subtract on Pop!_OS 26.04 (COSMIC).
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/asomervell/subtract/main/install.sh | bash

REPO="asomervell/subtract"
API_URL="https://api.github.com/repos/${REPO}/releases/latest"
TARBALL_URL="https://github.com/${REPO}/archive/refs/heads/main.tar.gz"

if ! command -v apt-get >/dev/null 2>&1 || ! command -v dpkg >/dev/null 2>&1; then
  echo "Error: Subtract requires Pop!_OS / Debian-based Linux with apt." >&2
  exit 1
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "==> Installing Subtract from github.com/${REPO}..."

DEB_URL="$(
  curl -fsSL "$API_URL" 2>/dev/null \
    | python3 -c '
import json, sys
try:
    data = json.load(sys.stdin)
    for asset in data.get("assets", []):
        if asset.get("name", "").endswith(".deb"):
            print(asset["browser_download_url"])
            break
except Exception:
    pass
' || true
)"

DEB_PATH=""
if [[ -n "$DEB_URL" ]]; then
  DEB_NAME="$(basename "$DEB_URL")"
  DEB_PATH="$TMP_DIR/$DEB_NAME"
  echo "==> Downloading release package: $DEB_NAME"
  curl -fsSL "$DEB_URL" -o "$DEB_PATH"
else
  echo "==> No GitHub release .deb found yet; building from main branch..."
  if ! command -v fakeroot >/dev/null 2>&1; then
    echo "==> Installing fakeroot to build the .deb package..."
    sudo apt-get update -qq
    sudo apt-get install -y -qq fakeroot
  fi
  curl -fsSL "$TARBALL_URL" | tar -xz -C "$TMP_DIR"
  SRC_DIR="$(find "$TMP_DIR" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
  (
    cd "$SRC_DIR"
    python3 scripts/build_configs.py
    bash scripts/build_deb.sh
  )
  DEB_PATH="$(find "$SRC_DIR/dist" -name '*.deb' | head -n 1)"
fi

if [[ -z "$DEB_PATH" || ! -f "$DEB_PATH" ]]; then
  echo "Error: Failed to locate or build the Subtract .deb package." >&2
  exit 1
fi

echo "==> Installing $(basename "$DEB_PATH") via apt..."
sudo apt-get update -qq
sudo apt-get install -y "$DEB_PATH"

echo "==> Applying Subtract to your desktop..."
subtract-apply

echo ""
echo "Subtract is installed! Log out and back in for a full refresh."
echo "To undo everything anytime, run: subtract-revert"
