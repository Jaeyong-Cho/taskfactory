# taskfactory

A desktop app that shows the tasks held in [Taskwarrior](https://taskwarrior.org). It runs the `task` command, so install Taskwarrior first. On a Mac, run `brew install task`.

## SSH hosts

The app shows the tasks of this computer, of the hosts in `~/.ssh/config`, and of those in `taskfactory/config.toml` under the configuration directory: `~/Library/Application Support` on macOS, `~/.config` on Linux, `%APPDATA%` on Windows. A host needs key-based access that asks for no password.

```toml
host = "my-server"       # `~/.ssh/config`의 호스트 별칭 또는 user@주소
task = "/usr/bin/task"   # 원격의 `task` 경로. 생략하면 `task`

[[machine]]              # 머신을 더 두려면 하나씩 추가
name = "빌드 서버"       # 생략하면 host
host = "user@build"
task = "~/bin/task"      # 생략하면 `task`
```

With `host`, that machine is shown first instead of this computer.

## Install on macOS

You need a Mac with Apple silicon. Run this command in a terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/Jaeyong-Cho/taskfactory/release/install.sh | bash
```

[`install.sh`](install.sh) copies the latest release to `/Applications/taskfactory.app`. To update the app, quit it and run the command again.

### Install from the dmg

1. Download `taskfactory-macos-arm64.dmg` from the [latest release](https://github.com/Jaeyong-Cho/taskfactory/releases/latest).
2. Open the dmg and drag **taskfactory** onto **Applications**.
3. Open the app. macOS blocks it because the app is not notarized by Apple.
4. In **System Settings > Privacy & Security**, click **Open Anyway**.

macOS does not block the app when you install it with `curl`.

## Install on Windows

Download `taskfactory-windows-x64.exe` from the [latest release](https://github.com/Jaeyong-Cho/taskfactory/releases/latest) and run it.
