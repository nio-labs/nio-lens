#!/usr/bin/env bash
set -euo pipefail

REPO="nio-labs/nio-lens"
OS="$(uname -s)"
ARCH="$(uname -m)"

case "$ARCH" in
  x86_64|amd64) ARCH="x86_64" ;;
  arm64|aarch64) ARCH="aarch64" ;;
  *) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac

echo "Installing NioLens for $OS ($ARCH)..."

API_URL="https://api.github.com/repos/${REPO}/releases/latest"
RELEASE_JSON="$(curl -fsSL "$API_URL")"

if [ "$OS" = "Darwin" ]; then
  ASSET_URL="$(printf '%s' "$RELEASE_JSON" | grep -oE 'https://[^"]+\.dmg' | head -n 1 || true)"
  if [ -z "$ASSET_URL" ]; then
    echo "No .dmg asset found in latest release. Check https://github.com/${REPO}/releases" >&2
    exit 1
  fi
  TMP_DMG="/tmp/NioLens.dmg"
  curl -fL "$ASSET_URL" -o "$TMP_DMG"
  hdiutil attach "$TMP_DMG" -nobrowse -quiet
  cp -R /Volumes/NioLens*/NioLens.app /Applications/
  hdiutil detach /Volumes/NioLens* -quiet || true
  rm -f "$TMP_DMG"
  echo "Installed NioLens.app to /Applications/NioLens.app"
elif [ "$OS" = "Linux" ]; then
  if command -v apt-get >/dev/null 2>&1; then
    ASSET_URL="$(printf '%s' "$RELEASE_JSON" | grep -oE "https://[^\"]+_${ARCH/x86_64/amd64}\.deb" | head -n 1 || true)"
    if [ -n "$ASSET_URL" ]; then
      TMP_DEB="/tmp/nio-lens.deb"
      curl -fL "$ASSET_URL" -o "$TMP_DEB"
      sudo apt-get update -qq
      sudo apt-get install -y "$TMP_DEB"
      rm -f "$TMP_DEB"
      echo "Installed NioLens (.deb)."
      exit 0
    fi
  fi

  ASSET_URL="$(printf '%s' "$RELEASE_JSON" | grep -oE 'https://[^"]+\.AppImage' | head -n 1 || true)"
  if [ -z "$ASSET_URL" ]; then
    echo "No Linux release asset found. Check https://github.com/${REPO}/releases" >&2
    exit 1
  fi
  INSTALL_DIR="${HOME}/.local/bin"
  mkdir -p "$INSTALL_DIR"
  curl -fL "$ASSET_URL" -o "${INSTALL_DIR}/niolens"
  chmod +x "${INSTALL_DIR}/niolens"
  echo "Installed NioLens AppImage to ${INSTALL_DIR}/niolens"
else
  echo "Unsupported OS: $OS (use install.ps1 on Windows)" >&2
  exit 1
fi
