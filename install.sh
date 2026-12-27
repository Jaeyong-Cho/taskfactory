#!/bin/bash
# Installs the latest taskfactory release into /Applications, or updates it:
# curl -fsSL https://raw.githubusercontent.com/Jaeyong-Cho/taskfactory/release/install.sh | bash
set -euo pipefail

main() { # called on the last line, so a download that is cut off runs nothing
  local url=https://github.com/Jaeyong-Cho/taskfactory/releases/latest/download/taskfactory-macos-arm64.dmg
  local app=/Applications/taskfactory.app

  if [[ $(sysctl -in hw.optional.arm64 2>/dev/null) != 1 ]]; then
    echo 'taskfactory needs a Mac with Apple silicon.' >&2
    exit 1
  fi

  work=$(mktemp -d)
  trap 'hdiutil detach -quiet "$work/mnt" 2>/dev/null || true; rm -rf "$work"' EXIT

  echo 'Downloading taskfactory...'
  curl -fL --progress-bar "$url" -o "$work/taskfactory.dmg"
  hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/mnt" "$work/taskfactory.dmg"
  rm -rf "$app"
  cp -R "$work/mnt/taskfactory.app" "$app"
  echo "Installed $app"
}

main
