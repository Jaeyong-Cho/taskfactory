#!/bin/sh
# Installs Taskwarrior where it is missing and sees that there is a .taskrc. Safe to run again.
# Over SSH it is one quoted word of `sh -c`, which the login shell reads first, so it holds no
# doubled backslash and no backslash before a single quote: fish would take these as escapes.

# A non-interactive shell on a Mac lacks Homebrew's directories.
PATH="$PATH:/opt/homebrew/bin:/usr/local/bin"

have() { command -v "$1" >/dev/null 2>&1; }

# Without `sudo`, the package manager says itself what it lacks.
as_root() {
  if [ "$(id -u)" != 0 ] && have sudo; then sudo "$@"; else "$@"; fi
}

install_task() {
  if [ "$(uname -s)" = Darwin ]; then
    if ! have brew; then
      installer=$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh) || return
      /bin/bash -c "$installer" || return
    fi
    brew install task
  elif have apt-get; then
    as_root apt-get update && as_root apt-get install -y taskwarrior
  elif have dnf; then
    as_root dnf install -y task
  elif have pacman; then
    as_root pacman -Sy --needed --noconfirm task
  elif have zypper; then
    as_root zypper --non-interactive install taskwarrior
  elif have apk; then
    # `task3-doc` holds the themes, without which `task3` does not run.
    as_root apk -U add task3 task3-doc
  else
    echo '지원하지 않는 시스템입니다. https://taskwarrior.org/download/ 를 보고 설치하세요.'
    return 1
  fi
}

# An empty one is enough; Taskwarrior asks to create it at its first run otherwise.
make_taskrc() {
  if [ -n "$TASKRC" ] && [ -e "$TASKRC" ]; then return; fi
  if [ -e "$HOME/.taskrc" ] || [ -e "${XDG_CONFIG_HOME:-$HOME/.config}/task/taskrc" ]; then return; fi
  : >"$HOME/.taskrc"
}

set_up() {
  if ! have task; then
    install_task && have task || return
  fi
  echo "task 위치: $(command -v task)"
  make_taskrc
}

if set_up; then
  status=0
  echo 'Taskwarrior 설치를 마쳤습니다. 앱으로 돌아가면 자동으로 갱신됩니다.'
else
  status=1
  echo 'Taskwarrior 설치에 실패했습니다. 위의 메시지를 확인한 뒤 앱으로 돌아가 다시 시도하세요.'
fi
# The terminal would close before the result could be read.
if [ -t 0 ]; then
  printf 'Enter 키를 누르면 닫습니다.'
  read -r _
fi
exit "$status"
