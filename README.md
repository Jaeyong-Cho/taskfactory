# taskfactory

A desktop app that shows the tasks held in [Taskwarrior](https://taskwarrior.org). It runs the `task` command, so install Taskwarrior first. On a Mac, run `brew install task`.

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
