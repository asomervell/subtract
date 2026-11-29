#!/usr/bin/env bash
set -euo pipefail

# One-command installer for Subtract on Ubuntu (26.04 / 24.04) and Pop!_OS (COSMIC).
# Usage:
#   curl -fsSL https://subtractos.com/install.sh | bash

REPO="asomervell/subtract"
API_URL="https://api.github.com/repos/${REPO}/releases/latest"
TARBALL_URL="https://github.com/${REPO}/archive/refs/heads/main.tar.gz"

if ! command -v apt-get >/dev/null 2>&1 || ! command -v dpkg >/dev/null 2>&1; then
  echo "Error: Subtract requires Ubuntu or Pop!_OS (Debian/apt-based Linux)." >&2
  exit 1
fi

ARCH="$(dpkg --print-architecture)"
OS_ID=""
OS_CODENAME=""
if [[ -r /etc/os-release ]]; then
  # shellcheck disable=SC1091
  source /etc/os-release
  OS_ID="${ID:-}"
  OS_CODENAME="${VERSION_CODENAME:-${UBUNTU_CODENAME:-}}"
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "==> Installing Subtract (${ARCH}) from subtractos.com / github.com/${REPO}..."

# ---------------------------------------------------------------------------
# 1. On stock Ubuntu without COSMIC, safely install cosmic-session from System76's
#    official apt repo with a surgical pin (ONLY cosmic-* packages, never replacing
#    Ubuntu's kernel, systemd, or base system).
# ---------------------------------------------------------------------------
INSTALLED_COSMIC_FRESH=0
if ! dpkg -s cosmic-session >/dev/null 2>&1; then
  if [[ "$OS_ID" == "ubuntu" || "$OS_ID" == "pop" ]]; then
    case "$OS_CODENAME" in
      resolute|noble) ;;
      *)
        echo "Warning: Ubuntu '${OS_CODENAME:-unknown}' is not officially tested (26.04 resolute / 24.04 noble recommended)." >&2
        ;;
    esac

    if [[ ! -f /etc/apt/sources.list.d/pop-os-release.sources && ! -f /etc/apt/sources.list.d/subtract-cosmic.sources ]]; then
      echo "==> Adding System76 COSMIC apt repository (strictly pinned to cosmic-* packages)..."
      sudo apt-get update -qq
      sudo apt-get install -y -qq curl gnupg ca-certificates

      KEYRING="/usr/share/keyrings/pop-os-archive.gpg"
      if [[ ! -f "$KEYRING" ]]; then
        curl -fsSL "https://keyserver.ubuntu.com/pks/lookup?op=get&search=0x204DD8AEC33A7AFF" \
          | gpg --dearmor \
          | sudo tee "$KEYRING" >/dev/null
      fi

      sudo tee /etc/apt/sources.list.d/subtract-cosmic.sources >/dev/null <<EOF
Types: deb
URIs: http://apt.pop-os.org/release
Suites: ${OS_CODENAME:-resolute}
Components: main
Signed-By: ${KEYRING}
EOF

      # Never replace stock Ubuntu base/kernel packages; only pull COSMIC desktop packages
      sudo tee /etc/apt/preferences.d/99-subtract-cosmic-only >/dev/null <<'EOF'
Package: *
Pin: release o=pop-os-release
Pin-Priority: 100

Package: cosmic-* libcosmic* xdg-desktop-portal-cosmic pop-fonts pop-icon-theme pop-sound-theme
Pin: release o=pop-os-release
Pin-Priority: 600
EOF
    fi

    echo "==> Installing COSMIC desktop (cosmic-session)..."
    sudo apt-get update -qq
    sudo apt-get install -y cosmic-session
    INSTALLED_COSMIC_FRESH=1
  else
    echo "Warning: cosmic-session is not installed and OS '${OS_ID:-unknown}' is not Ubuntu/Pop!_OS." >&2
    echo "         Continuing with Subtract package installation; install COSMIC desktop to use it." >&2
  fi
fi

# ---------------------------------------------------------------------------
# 2. Download latest Subtract (.deb) & Subtract Settings (.deb) from GitHub Releases
# ---------------------------------------------------------------------------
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

if ! command -v ghostty >/dev/null 2>&1 && apt-cache show ghostty >/dev/null 2>&1; then
  echo "==> Installing Ghostty terminal..."
  sudo apt-get install -y ghostty || true
fi

if command -v subtract-icons-install >/dev/null 2>&1; then
  echo "==> Installing MacTahoe icons, cursors & Light/Dark translucent glass variants..."
  sudo subtract-icons-install
fi

if command -v subtract-gtk-install >/dev/null 2>&1; then
  echo "==> Installing MacTahoe GTK3/GTK4/libadwaita themes (with macOS traffic lights)..."
  sudo subtract-gtk-install
fi

echo "==> Applying Subtract to your desktop..."
subtract-apply

if command -v subtract-branding >/dev/null 2>&1; then
  echo "==> Syncing Subtract boot/load screen and login screen branding..."
  sudo subtract-branding --apply --user "$(id -un)" || true
fi

echo ""
echo "Subtract is installed!"
if [[ "$INSTALLED_COSMIC_FRESH" -eq 1 ]]; then
  echo "  -> Log out, click the session gear icon at login, and select 'COSMIC'."
else
  echo "  -> Log out and back in for a full refresh of glass, cursors, and panels."
fi
echo "  -> Open 'Subtract Settings' from the COSMIC Launcher to customize glass, panel, and dock."
echo "  -> To undo everything anytime, run: subtract-revert"
