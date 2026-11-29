#!/usr/bin/env bash
set -euo pipefail

# One-command installer for Subtract (+ Subtract Settings) on Pop!_OS 26.04 (COSMIC).
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/asomervell/subtract/main/install.sh | bash

REPO="asomervell/subtract"
API_URL="https://api.github.com/repos/${REPO}/releases/latest"
TARBALL_URL="https://github.com/${REPO}/archive/refs/heads/main.tar.gz"

if ! command -v apt-get >/dev/null 2>&1 || ! command -v dpkg >/dev/null 2>&1; then
  echo "Error: Subtract requires Pop!_OS / Debian-based Linux with apt." >&2
  exit 1
fi

ARCH="$(dpkg --print-architecture)"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "==> Installing Subtract (${ARCH}) from github.com/${REPO}..."

RELEASE_JSON="$(curl -fsSL "$API_URL" 2>/dev/null || true)"

THEME_DEB_URL=""
SETTINGS_DEB_URL=""
if [[ -n "$RELEASE_JSON" ]]; then
  read -r THEME_DEB_URL SETTINGS_DEB_URL <<<"$(
    printf '%s' "$RELEASE_JSON" | python3 -c '
import json, sys
arch = sys.argv[1]
theme_url = ""
settings_url = ""
try:
    data = json.load(sys.stdin)
    for asset in data.get("assets", []):
        name = asset.get("name", "")
        url = asset.get("browser_download_url", "")
        if name.startswith("subtract_") and name.endswith("_all.deb"):
            theme_url = url
        elif name.startswith("subtract-settings_") and name.endswith(f"_{arch}.deb"):
            settings_url = url
except Exception:
    pass
print(theme_url, settings_url)
' "$ARCH"
  )"
fi

DEBS_TO_INSTALL=()

if [[ -n "$THEME_DEB_URL" ]]; then
  THEME_DEB_PATH="$TMP_DIR/$(basename "$THEME_DEB_URL")"
  echo "==> Downloading release package: $(basename "$THEME_DEB_URL")"
  curl -fsSL "$THEME_DEB_URL" -o "$THEME_DEB_PATH"
  DEBS_TO_INSTALL+=("$THEME_DEB_PATH")

  if [[ -n "$SETTINGS_DEB_URL" ]]; then
    SETTINGS_DEB_PATH="$TMP_DIR/$(basename "$SETTINGS_DEB_URL")"
    echo "==> Downloading release package: $(basename "$SETTINGS_DEB_URL")"
    curl -fsSL "$SETTINGS_DEB_URL" -o "$SETTINGS_DEB_PATH"
    DEBS_TO_INSTALL+=("$SETTINGS_DEB_PATH")
  fi
else
  echo "==> No GitHub release .deb found yet; building Subtract theme from main branch..."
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
  BUILT_DEB="$(find "$SRC_DIR/dist" -name 'subtract_*_all.deb' | head -n 1)"
  if [[ -n "$BUILT_DEB" && -f "$BUILT_DEB" ]]; then
    DEBS_TO_INSTALL+=("$BUILT_DEB")
  fi
fi

if [[ "${#DEBS_TO_INSTALL[@]}" -eq 0 ]]; then
  echo "Error: Failed to locate or build the Subtract .deb package." >&2
  exit 1
fi

echo "==> Installing packages via apt..."
sudo apt-get update -qq
sudo apt-get install -y "${DEBS_TO_INSTALL[@]}"

if command -v subtract-icons-install >/dev/null 2>&1; then
  echo "==> Installing MacTahoe icons (+ Light & Dark translucent monochrome glass variants)..."
  sudo subtract-icons-install
fi

echo "==> Applying Subtract to your desktop..."
subtract-apply

echo ""
echo "Subtract is installed! Log out and back in for a full refresh."
echo "Open 'Subtract Settings' from the COSMIC Launcher to customize glass, panel, and dock."
echo "To undo everything anytime, run: subtract-revert"
