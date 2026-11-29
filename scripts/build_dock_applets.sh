#!/usr/bin/env bash
set -euo pipefail

# Build and optionally install Subtract's symmetric dock applets
# (cosmic-app-list, cosmic-panel-button, cosmic-applet-minimize) into ~/.local/bin.
# Zero /usr/bin modifications — 100% apt-safe and reversible via subtract-revert.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
UPSTREAM_REV="cb3ea91"
SRC_DIR="$ROOT/build/cosmic-applets"
PATCH_FILE="$ROOT/patches/cosmic-applets-symmetric-dock.patch"
MODE="${1:---install-user}"

if [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
fi

if [[ ! -f "$SRC_DIR/Cargo.toml" ]]; then
  echo "Fetching pop-os/cosmic-applets @ ${UPSTREAM_REV} ..."
  rm -rf "$SRC_DIR"
  mkdir -p "$SRC_DIR"
  curl -fsSL "https://github.com/pop-os/cosmic-applets/archive/${UPSTREAM_REV}.tar.gz" \
    | tar -xz --strip-components=1 -C "$SRC_DIR"
  if [[ -f "$PATCH_FILE" ]]; then
    echo "Applying $PATCH_FILE ..."
    patch -d "$SRC_DIR" -p1 < "$PATCH_FILE"
  fi
fi

echo "Building symmetric dock applets (cosmic-app-list, cosmic-panel-button, cosmic-applet-minimize) ..."
(
  cd "$SRC_DIR"
  cargo build --release -p cosmic-app-list -p cosmic-panel-button -p cosmic-applet-minimize
)

if [[ "$MODE" == "--build-only" ]]; then
  echo "Built release binaries in $SRC_DIR/target/release/"
  exit 0
fi

USER_BIN_DIR="$HOME/.local/bin"
mkdir -p "$USER_BIN_DIR"
install -m 0755 "$SRC_DIR/target/release/cosmic-app-list" "$USER_BIN_DIR/subtract-cosmic-app-list"
install -m 0755 "$SRC_DIR/target/release/cosmic-panel-button" "$USER_BIN_DIR/subtract-cosmic-panel-button"
install -m 0755 "$SRC_DIR/target/release/cosmic-applet-minimize" "$USER_BIN_DIR/subtract-cosmic-applet-minimize"
echo "Installed user-space dock applets to $USER_BIN_DIR/subtract-cosmic-*"
echo "Run 'make apply' (or subtract-apply) to activate them."
