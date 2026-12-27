#!/bin/bash
# Installs the latest taskfactory release, or updates it, into /Applications on a Mac and into
# ~/.local on Linux:
# curl -fsSL https://raw.githubusercontent.com/Jaeyong-Cho/taskfactory/release/install.sh | bash
set -euo pipefail

releases=https://github.com/Jaeyong-Cho/taskfactory/releases/latest/download

fail() {
  echo "$1" >&2
  exit 1
}

download() { # download <asset>: into the work directory
  work=$(mktemp -d)
  trap 'hdiutil detach -quiet "$work/mnt" 2>/dev/null || true; rm -rf "$work"' EXIT
  echo 'Downloading taskfactory...'
  # Gives up on a download that has stalled for a minute.
  curl -fL --progress-bar --speed-limit 1 --speed-time 60 "$releases/$1" -o "$work/$1"
}

install_macos() {
  local asset=taskfactory-macos-arm64.dmg
  local app=/Applications/taskfactory.app

  [[ $(sysctl -in hw.optional.arm64 2>/dev/null) == 1 ]] || fail 'taskfactory needs a Mac with Apple silicon.'
  download "$asset"
  hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/mnt" "$work/$asset"
  # Copied aside first, so that a failed copy leaves the old app.
  rm -rf "$app.new"
  cp -R "$work/mnt/taskfactory.app" "$app.new"
  rm -rf "$app"
  mv "$app.new" "$app"
  echo "Installed $app"
}

install_linux() {
  local asset=taskfactory-linux-x64.tar.gz
  local bin=$HOME/.local/bin/taskfactory
  local share=${XDG_DATA_HOME:-$HOME/.local/share}

  [[ $(uname -m) == x86_64 ]] || fail 'taskfactory for Linux needs an x86_64 computer.'
  download "$asset"
  tar -xzf "$work/$asset" -C "$work"
  install -D -m 755 "$work/taskfactory" "$bin"
  install -D -m 644 "$work/icon.svg" "$share/icons/hicolor/scalable/apps/taskfactory.svg"
  # ~/.local/bin may be off the PATH of the desktop, so the entry names the binary in full.
  sed "s|^Exec=.*|Exec=\"$bin\"|" "$work/taskfactory.desktop" >"$work/entry"
  install -D -m 644 "$work/entry" "$share/applications/taskfactory.desktop"
  echo "Installed $bin"
}

main() { # called on the last line, so a download that is cut off runs nothing
  case $(uname -s) in
  Darwin) install_macos ;;
  Linux) install_linux ;;
  *) fail 'This script installs on macOS and Linux only.' ;;
  esac
}

main
