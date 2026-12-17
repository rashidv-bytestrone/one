#!/usr/bin/env bash
set -euo pipefail

# Local macOS build-and-install script for OneApp.
# Usage:
#   1) Inside cloned repo:   ./scripts/install-mac.sh
#   2) Standalone with URL:  bash install-mac.sh https://github.com/<org>/<repo>.git

DEFAULT_REPO_URL="https://github.com/rashidv-bytestrone/one.git"
REPO_URL="${1:-${ONEAPP_REPO_URL:-$DEFAULT_REPO_URL}}"
APP_NAME="OneApp"
INSTALL_DEST="/Applications/${APP_NAME}.app"

if [ "$(uname -s)" != "Darwin" ]; then
  echo "Error: OneApp macOS installer only runs on macOS." >&2
  exit 1
fi

# 1. Ensure Xcode Command Line Tools are available (required for linking Rust/WebKit on macOS)
if ! xcode-select -p >/dev/null 2>&1; then
  echo "Xcode Command Line Tools are required. Triggering Apple installer..."
  xcode-select --install || true
  echo "Finish installing Command Line Tools, then re-run this script."
  exit 1
fi

# 2. Ensure Rust toolchain is installed
if ! command -v cargo >/dev/null 2>&1; then
  if [ -f "$HOME/.cargo/env" ]; then
    # shellcheck source=/dev/null
    source "$HOME/.cargo/env"
  fi
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust not found. Installing rustup (stable)..."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable
  # shellcheck source=/dev/null
  source "$HOME/.cargo/env"
fi

# 3. Locate local repo or clone into a temporary directory
TMP_DIR=""
cleanup() {
  if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
}
trap cleanup EXIT

SCRIPT_SOURCE="${BASH_SOURCE[0]:-}"
if [ -n "$SCRIPT_SOURCE" ] && [ -f "$SCRIPT_SOURCE" ]; then
  SCRIPT_DIR="$(cd "$(dirname "$SCRIPT_SOURCE")" && pwd)"
else
  SCRIPT_DIR=""
fi
if [ -n "$SCRIPT_DIR" ] && [ -f "$SCRIPT_DIR/../Cargo.toml" ]; then
  WORK_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
elif [ -f "./Cargo.toml" ] && [ -x "./scripts/package-mac.sh" ]; then
  WORK_DIR="$(pwd)"
else
  if [ -z "$REPO_URL" ]; then
    echo "Usage: bash install-mac.sh <git-repo-url>" >&2
    exit 1
  fi
  if ! command -v git >/dev/null 2>&1; then
    echo "Error: git is required to clone $REPO_URL" >&2
    exit 1
  fi
  TMP_DIR="$(mktemp -d)"
  echo "Cloning $REPO_URL..."
  git clone --depth 1 "$REPO_URL" "$TMP_DIR/oneapp"
  WORK_DIR="$TMP_DIR/oneapp"
fi

# 4. Build OneApp.app locally in release mode
echo "Building ${APP_NAME}.app locally (first build takes ~1-2 minutes)..."
bash "$WORK_DIR/scripts/package-mac.sh" --app-only

# 5. Stop any currently running OneApp instance so the updated binary actually launches
if pgrep -x "$APP_NAME" >/dev/null 2>&1; then
  echo "Closing running ${APP_NAME} before updating..."
  osascript -e "tell application \"${APP_NAME}\" to quit" >/dev/null 2>&1 || true
  for _ in 1 2 3 4 5; do
    pgrep -x "$APP_NAME" >/dev/null 2>&1 || break
    sleep 0.4
  done
  pkill -x "$APP_NAME" >/dev/null 2>&1 || true
fi

# 6. Install into /Applications (or ~/Applications if /Applications is not writable) and launch
INSTALLED_PATH=""
if [ -w "/Applications" ]; then
  if rm -rf "$INSTALL_DEST" 2>/dev/null && cp -R "$WORK_DIR/dist/${APP_NAME}.app" "$INSTALL_DEST" 2>/dev/null; then
    INSTALLED_PATH="$INSTALL_DEST"
  fi
fi

if [ -z "$INSTALLED_PATH" ]; then
  USER_APPS="$HOME/Applications"
  mkdir -p "$USER_APPS"
  INSTALLED_PATH="$USER_APPS/${APP_NAME}.app"
  echo "/Applications is not writable without admin rights; installing to $INSTALLED_PATH instead..."
  rm -rf "$INSTALLED_PATH"
  cp -R "$WORK_DIR/dist/${APP_NAME}.app" "$INSTALLED_PATH"
fi

echo "Installed to $INSTALLED_PATH! Launching ${APP_NAME}..."
open "$INSTALLED_PATH"
