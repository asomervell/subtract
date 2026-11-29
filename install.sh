#!/usr/bin/env bash
set -euo pipefail

# One-command installer for Subtract on Pop!_OS, Ubuntu (26.04 / 24.04), and Debian (COSMIC).
# Usage:
#   curl -fsSL https://subtractos.com/install.sh | bash

REPO="asomervell/subtract"
API_URL="https://api.github.com/repos/${REPO}/releases/latest"
TARBALL_URL="https://github.com/${REPO}/archive/refs/heads/main.tar.gz"
REMOTE=0
REMOTE_SCALE=1
REMOTE_GEOMETRY=""
REMOTE_FPS=30
REMOTE_RENDERER=software
REMOTE_RENDER_NODE=/dev/dri/renderD128
for option in "$@"; do
  case "$option" in
    --remote) REMOTE=1 ;;
    --scale=1|--scale=1.25|--scale=1.5|--scale=1.75|--scale=2) REMOTE_SCALE="${option#*=}" ;;
    --geometry=*) REMOTE_GEOMETRY="${option#*=}" ;;
    --fps=15|--fps=24|--fps=30|--fps=60) REMOTE_FPS="${option#*=}" ;;
    --renderer=software|--renderer=gpu) REMOTE_RENDERER="${option#*=}" ;;
    --render-node=*) REMOTE_RENDER_NODE="${option#*=}" ;;
    -h|--help)
      echo "Usage: bash install.sh [--remote] [--scale=1|1.25|1.5|1.75|2] [--geometry=WIDTHxHEIGHT] [--fps=15|24|30|60]"
      echo "--remote adds a localhost-only VNC desktop for this dedicated user (SSH tunnel required)."
      echo "GPU hosts: add --renderer=gpu [--render-node=/dev/dri/renderD128] after installing the graphics driver."
      exit 0 ;;
    *) echo "Unknown option: $option" >&2; exit 2 ;;
  esac
done
if [[ "$REMOTE" -eq 1 && "$EUID" -eq 0 ]]; then
  echo "Run --remote as the intended desktop user with sudo access, not as root." >&2
  exit 2
fi

if ! command -v apt-get >/dev/null 2>&1 || ! command -v dpkg >/dev/null 2>&1; then
  echo "Error: Subtract requires a Debian/Ubuntu/Pop!_OS (apt-based) Linux system." >&2
  exit 1
fi

if [[ "$EUID" -eq 0 ]]; then
  SUDO=""
elif command -v sudo >/dev/null 2>&1; then
  SUDO="sudo"
else
  echo "Error: Please run as root or install sudo first." >&2
  exit 1
fi

# Prevent debconf / cosmic-greeter / needrestart TUI dialogs from hanging when piped via curl | bash
apt_install() {
  $SUDO env DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=a \
    apt-get install -y \
    -o Dpkg::Options::="--force-confdef" \
    -o Dpkg::Options::="--force-confold" \
    "$@"
}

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

echo "==> Installing Subtract (${ARCH}, ${OS_ID:-linux} ${OS_CODENAME:-}) from subtractos.com / github.com/${REPO}..."

# ---------------------------------------------------------------------------
# 0. Ensure baseline utilities exist on minimal/hosted images
# ---------------------------------------------------------------------------
MISSING_BASE=()
command -v curl >/dev/null 2>&1 || MISSING_BASE+=(curl)
command -v gpg >/dev/null 2>&1 || MISSING_BASE+=(gnupg)
command -v python3 >/dev/null 2>&1 || MISSING_BASE+=(python3)
command -v xz >/dev/null 2>&1 || MISSING_BASE+=(xz-utils)
command -v tar >/dev/null 2>&1 || MISSING_BASE+=(tar)
command -v gsettings >/dev/null 2>&1 || MISSING_BASE+=(libglib2.0-bin)
for package in gsettings-desktop-schemas dconf-gsettings-backend; do
  [[ "$(dpkg-query -W -f='${db:Status-Status}' "$package" 2>/dev/null || true)" == installed ]] || MISSING_BASE+=("$package")
done
[[ -d /etc/ssl/certs ]] || MISSING_BASE+=(ca-certificates)
if [[ "${#MISSING_BASE[@]}" -gt 0 ]]; then
  echo "==> Installing prerequisites: ${MISSING_BASE[*]}..."
  $SUDO apt-get update -qq
  apt_install -qq "${MISSING_BASE[@]}" ca-certificates
fi

# ---------------------------------------------------------------------------
# 1. Install COSMIC desktop (cosmic-session) if not already present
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
      KEYRING="/usr/share/keyrings/pop-os-archive.gpg"
      if [[ ! -f "$KEYRING" ]]; then
        curl -fsSL "https://keyserver.ubuntu.com/pks/lookup?op=get&search=0x204DD8AEC33A7AFF" \
          | gpg --dearmor \
          | $SUDO tee "$KEYRING" >/dev/null
      fi

      $SUDO tee /etc/apt/sources.list.d/subtract-cosmic.sources >/dev/null <<EOF
Types: deb
URIs: http://apt.pop-os.org/release
Suites: ${OS_CODENAME:-resolute}
Components: main
Signed-By: ${KEYRING}
EOF

      # Never replace stock Ubuntu base/kernel packages; only pull COSMIC desktop packages
      $SUDO tee /etc/apt/preferences.d/99-subtract-cosmic-only >/dev/null <<'EOF'
Package: *
Pin: release o=pop-os-release
Pin-Priority: 100

Package: cosmic-* libcosmic* xdg-desktop-portal-cosmic pop-fonts pop-icon-theme pop-sound-theme
Pin: release o=pop-os-release
Pin-Priority: 600
EOF
    fi

    echo "==> Installing COSMIC desktop (cosmic-session)..."
    $SUDO apt-get update -qq
    apt_install cosmic-session
    INSTALLED_COSMIC_FRESH=1
  elif [[ "$OS_ID" == "debian" ]]; then
    $SUDO apt-get update -qq
    if apt-cache show cosmic-session >/dev/null 2>&1; then
      echo "==> Installing COSMIC desktop (cosmic-session) from Debian repositories..."
      apt_install cosmic-session
      INSTALLED_COSMIC_FRESH=1
    elif apt-cache show cosmic-epoch-monorepo >/dev/null 2>&1; then
      echo "==> Installing COSMIC desktop (cosmic-epoch-monorepo)..."
      apt_install cosmic-epoch-monorepo
      INSTALLED_COSMIC_FRESH=1
    else
      echo "Warning: cosmic-session is not available in stock Debian (${OS_CODENAME:-unknown}) apt repos." >&2
      echo "         System76's COSMIC apt repo targets Ubuntu 24.04/26.04 & Pop!_OS." >&2
      echo "         Continuing to install Subtract packages, themes, icons, and symmetric dock applets;" >&2
      echo "         install COSMIC desktop (or use Ubuntu 24.04/26.04) and re-run 'subtract-apply' to activate." >&2
    fi
  else
    echo "Warning: cosmic-session is not installed and OS '${OS_ID:-unknown}' is not Ubuntu/Pop!_OS/Debian." >&2
    echo "         Continuing with Subtract package installation; install COSMIC desktop to use it." >&2
  fi
fi

# ---------------------------------------------------------------------------
# 2. Download latest Subtract, Settings & Symmetric Dock Applets (.deb) from GitHub Releases
# ---------------------------------------------------------------------------
RELEASE_JSON="$(curl -fsSL "$API_URL" 2>/dev/null || true)"

THEME_DEB_URL=""
SETTINGS_DEB_URL=""
DOCK_DEB_URL=""
ICONS_DEB_URL=""
WAYVNC_DEB_URL=""
if [[ -n "$RELEASE_JSON" ]]; then
  mapfile -t RELEASE_URLS < <(
    printf '%s' "$RELEASE_JSON" | python3 -c '
import json, sys
arch = sys.argv[1]
theme_url = ""
settings_url = ""
dock_url = ""
icons_url = ""
wayvnc_url = ""
try:
    data = json.load(sys.stdin)
    for asset in data.get("assets", []):
        name = asset.get("name", "")
        url = asset.get("browser_download_url", "")
        if name.startswith("subtract_") and name.endswith("_all.deb"):
            theme_url = url
        elif name.startswith("subtract-settings_") and name.endswith(f"_{arch}.deb"):
            settings_url = url
        elif name.startswith("subtract-dock-applets_") and name.endswith(f"_{arch}.deb"):
            dock_url = url
        elif name.startswith("subtract-icons_") and name.endswith("_all.deb"):
            icons_url = url
        elif name.startswith("subtract-wayvnc_") and name.endswith(f"_{arch}.deb"):
            wayvnc_url = url
except Exception:
    pass
print(theme_url)
print(settings_url)
print(dock_url)
print(icons_url)
print(wayvnc_url)
' "$ARCH"
  )
  THEME_DEB_URL="${RELEASE_URLS[0]:-}"
  SETTINGS_DEB_URL="${RELEASE_URLS[1]:-}"
  DOCK_DEB_URL="${RELEASE_URLS[2]:-}"
  ICONS_DEB_URL="${RELEASE_URLS[3]:-}"
  WAYVNC_DEB_URL="${RELEASE_URLS[4]:-}"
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

  if [[ -n "$DOCK_DEB_URL" ]]; then
    DOCK_DEB_PATH="$TMP_DIR/$(basename "$DOCK_DEB_URL")"
    echo "==> Downloading release package: $(basename "$DOCK_DEB_URL")"
    curl -fsSL "$DOCK_DEB_URL" -o "$DOCK_DEB_PATH"
    DEBS_TO_INSTALL+=("$DOCK_DEB_PATH")
  fi
  if [[ -n "$ICONS_DEB_URL" ]]; then
    ICONS_DEB_PATH="$TMP_DIR/$(basename "$ICONS_DEB_URL")"
    echo "==> Downloading pre-generated icons: $(basename "$ICONS_DEB_URL")"
    curl -fsSL "$ICONS_DEB_URL" -o "$ICONS_DEB_PATH"
    DEBS_TO_INSTALL+=("$ICONS_DEB_PATH")
  fi
  if [[ "$REMOTE" -eq 1 && -n "$WAYVNC_DEB_URL" ]]; then
    WAYVNC_DEB_PATH="$TMP_DIR/$(basename "$WAYVNC_DEB_URL")"
    echo "==> Downloading native Wayland remote runtime: $(basename "$WAYVNC_DEB_URL")"
    curl -fsSL "$WAYVNC_DEB_URL" -o "$WAYVNC_DEB_PATH"
    DEBS_TO_INSTALL+=("$WAYVNC_DEB_PATH")
  fi
else
  echo "==> No GitHub release .deb found yet; building Subtract theme from main branch..."
  if ! command -v fakeroot >/dev/null 2>&1; then
    echo "==> Installing fakeroot to build the .deb package..."
    $SUDO apt-get update -qq
    apt_install -qq fakeroot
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
$SUDO apt-get update -qq
apt_install "${DEBS_TO_INSTALL[@]}"

if ! command -v ghostty >/dev/null 2>&1 && apt-cache show ghostty >/dev/null 2>&1; then
  echo "==> Installing Ghostty terminal..."
  apt_install ghostty || true
fi

HAVE_PREBUILT_ICONS=1
for theme in MacTahoe MacTahoe-light MacTahoe-dark MacTahoe-Glass-Light MacTahoe-Glass-Dark MacTahoe-cursors MacTahoe-dark-cursors; do
  [[ -s "/usr/share/icons/$theme/index.theme" ]] || HAVE_PREBUILT_ICONS=0
done
if [[ "$HAVE_PREBUILT_ICONS" -eq 1 ]]; then
  echo "==> Using installed pre-generated icon themes."
elif [[ -n "$ICONS_DEB_URL" ]]; then
  echo "Error: the pre-generated icon package is incomplete; refusing to regenerate it on this machine." >&2
  exit 1
elif command -v subtract-icons-install >/dev/null 2>&1; then
  # Compatibility for older releases/source installations without the icon package.
  echo "==> Installing MacTahoe icons, cursors & Light/Dark translucent glass variants..."
  $SUDO subtract-icons-install
fi

if command -v subtract-gtk-install >/dev/null 2>&1; then
  echo "==> Installing MacTahoe GTK3/GTK4/libadwaita themes (with macOS traffic lights)..."
  $SUDO subtract-gtk-install
fi

echo "==> Applying Subtract to your desktop..."
subtract-apply

if [[ "$REMOTE" -eq 1 ]]; then
  command -v subtract-remote >/dev/null 2>&1 || {
    echo "This release does not include subtract-remote; install a release that contains remote support." >&2
    exit 1
  }
  REMOTE_OPTIONS=(--scale "$REMOTE_SCALE" --fps "$REMOTE_FPS" --renderer "$REMOTE_RENDERER" --render-node "$REMOTE_RENDER_NODE")
  [[ -n "$REMOTE_GEOMETRY" ]] && REMOTE_OPTIONS+=(--geometry "$REMOTE_GEOMETRY")
  subtract-remote setup "${REMOTE_OPTIONS[@]}"
fi

if command -v subtract-doctor >/dev/null 2>&1; then
  subtract-doctor
fi

if command -v subtract-branding >/dev/null 2>&1; then
  echo "==> Syncing Subtract boot/load screen and login screen branding..."
  $SUDO subtract-branding --apply --user "$(id -un)" || true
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
echo "  -> GTK/Subtract window buttons are themed; stock COSMIC app titlebars require upstream toolkit support."
