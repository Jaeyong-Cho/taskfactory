# taskfactory

A desktop app that shows the tasks held in [Taskwarrior](https://taskwarrior.org). It runs on macOS, Linux and Windows, and shows the tasks of this computer or of a host reached over SSH. On Windows nothing else needs installing.

## Taskwarrior

The app runs the `task` command. On Windows it carries [`task.exe`](https://github.com/Jaeyong-Cho/taskwarrior-powershell), puts it in `%LOCALAPPDATA%\taskfactory`, and reads the database that Taskwarrior and that `task.exe` use, `%USERPROFILE%\.task` by default. It holds software of others, listed in [THIRD-PARTY-NOTICES.txt](https://github.com/Jaeyong-Cho/taskwarrior-powershell/releases/latest/download/THIRD-PARTY-NOTICES.txt).

So that `task` also works in a terminal on Windows, the app looks for a `task.exe` on the `PATH` when it starts. If there is none, it runs the [installer of taskwarrior-powershell](https://github.com/Jaeyong-Cho/taskwarrior-powershell#install), which puts the latest one in `%LOCALAPPDATA%\Programs\taskwarrior-powershell` and adds that directory to your `PATH`. Open a new terminal to use it.

Elsewhere, where `task` or its `.taskrc` is missing, a button under the error sets it up: **Install Taskwarrior** or **Set up Taskwarrior**. The button opens a terminal, where you can type the passwords it asks for, and runs [`assets/install-task.sh`](assets/install-task.sh) on the machine whose tasks you are looking at. When it is done, return to the app, which refreshes by itself.

The script installs with Homebrew on a Mac, installing Homebrew first if there is none, and with `apt-get`, `dnf`, `pacman`, `zypper` or `apk` on Linux. On Windows the button is offered for SSH hosts only, since the app carries its own `task`. It creates an empty `~/.taskrc` if there is no `.taskrc`. There is no button when the configuration file names the `task` path.

## Refresh

The app checks every 5 seconds whether the tasks have changed, and refreshes when they have. It also refreshes when you return to its window, and when you press the refresh button or Cmd+R (Ctrl+R on Linux and Windows). After a failed refresh it stops checking until one of these succeeds.

## Unseen changes

A bell at the top lists what happened to tasks since you last saw them, also while the app was closed or showed another machine: a task was created, started, stopped, completed or deleted, gained an annotation, or its due date changed. Tasks outside the active context count too. While a task is listed, a red dot marks its row in the table, and its project and every project above it in the side panel; while the **Projects** folder is folded, the dot shows on it. A completed task in the list shows in the table even while completed tasks are hidden, and hides again once you have seen it and neither the detail panel nor the detail dialog of the [Timeline](#timeline) shows it. A click on a line opens the task, and **Mark all as seen** empties the list. A task also leaves the list when the detail panel or the detail dialog of the [Timeline](#timeline) shows it, or when it is back as you last saw it. What you have seen is kept on this computer for each machine, so the first time you connect to one, the list is empty.

## System alerts

While the app runs, a change also sends a system alert, whether or not its window is in front. It gives the title of the task and what happened to it, or the number of tasks when several changed at once, and a click opens that task or the list of the bell. There is no alert for the task whose details the active window shows, or for changes found when the app starts or switches to another machine. To turn the alerts off, click the settings button at the top right and uncheck **System alerts**; the red dots and the list of the bell stay. The app remembers your choice.

On macOS, only the app bundle sends alerts, not the bare binary. macOS asks for permission when the app sends its first alert, with a notification in the top right corner of the screen that is easy to miss, and that alert is not shown. If none arrive, pick **Open notification settings** from the settings button and allow them for taskfactory. The item opens the notification settings on Windows too; Linux has no common place for them, so the menu leaves it out there.

## Attachments

A click on an image or a link to a file in an annotation shows it in a panel over the app: an image, or the text of a text file of up to 1 MiB. The text is syntax highlighted by the file extension. A Markdown file (`.md` or `.markdown`) is shown rendered, and the button in the title switches to its source and back. To close the panel, press Esc, click its close button or click outside it. The button beside the close button opens the file in the default app instead. Other files, such as PDFs, open in the default app right away.

## Timeline

The Timeline button at the top shows the tasks on a time axis in the table's place, and a second click brings the table back. The side panel's filters and the search apply to it as to the table, and it shows every task they leave, without pages. It opens with now in view, marked by a red line; scroll sideways for the past and the future. The axis reaches five years either way: a date beyond that, such as `due:someday`, is drawn at its end, and hovering tells the real one.

The buttons above it pick what a column is: **Hours**, **Days** (the default), **Weeks** (from Monday) or **Months**. The time in view stays in view, and **Today** brings now back. The next launch starts with the Timeline or the table as you left it, on the same scale.

| Task | Shown as |
| --- | --- |
| Completed | A bar from its creation to its completion, the same span as **Elapsed** in the table |
| Active | A bar from its start to now, and a pale bar from now to the deadline |
| Not started, with `scheduled` and `due` | A pale bar from the one to the other |
| Not started, with one of them | A mark at that time |
| Not started, with neither | Its title under **Undated** |

A flag marks each deadline. An open task past its deadline is red. Tasks are grouped by project, in the order they begin; the undated ones follow in each group, each after the tasks it depends on. Hover over a bar or mark to see the title and dates, and click it to open the task in the detail panel. Arrows join the task in the panel to the tasks it depends on and to those that depend on it, each pointing at the task that waits. Tasks the filters hide get none. The row of a task with an unseen change has a red dot.

The button with two arrows, at the end of those above the Timeline, expands it into a dialog that nearly fills the window, at the same scale and time. A click on a task there opens its details in a smaller dialog on top. Following a dependency changes what that dialog shows, with a way back, and leaves the filters as they are. A task shown in this dialog counts as seen. Esc or a click outside closes the dialog on top only.

## Activity

Under **Activity** in the side panel, pick a row to show the tasks worked on or completed today, this week (from Monday) or this month, in local time. Click it again to clear it. The number beside a row counts all such tasks. While a row is picked, the completed tasks among them show even if completed tasks are hidden.

A task counts as worked on when it was completed in that span, or is active now. Taskwarrior erases a task's start time when you stop or complete it, so a task that you started and stopped again is not listed.

## Language

The app is in English or Korean. It starts in Korean when the language of your system is Korean, and in English otherwise. To switch, click the settings button at the top right and pick **한국어로 전환** or **Switch to English**. The app remembers your choice.

## SSH hosts

The app shows the tasks of this computer, of the hosts in `~/.ssh/config`, and of those in `taskfactory/config.toml` under the configuration directory: `~/Library/Application Support` on macOS, `~/.config` on Linux, `%APPDATA%` on Windows. The app never asks for a password when it reads a host, so a host needs key-based access.

```toml
host = "my-server"       # host alias of `~/.ssh/config`, or user@address
task = "/usr/bin/task"   # path of `task` on the host. `task` if left out

[[machine]]              # add one for each further machine
name = "build server"    # host if left out
host = "user@build"
task = "~/bin/task"      # `task` if left out
```

With `host`, that machine is shown first instead of this computer.

## Updates

When there is a new release, a button **Update** appears at the top right of the app. It installs the release, and **Restart** then opens the new version.

## Install on macOS

You need a Mac with Apple silicon. Run this command in a terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/Jaeyong-Cho/taskfactory/release/install.sh | bash
```

[`install.sh`](install.sh) copies the latest release to `/Applications/taskfactory.app`. To update the app, use the [button in the app](#updates), or quit it and run the command again.

### Install from the dmg

1. Download `taskfactory-macos-arm64.dmg` from the [latest release](https://github.com/Jaeyong-Cho/taskfactory/releases/latest).
2. Open the dmg and drag **taskfactory** onto **Applications**.
3. Open the app. macOS blocks it because the app is not notarized by Apple.
4. In **System Settings > Privacy & Security**, click **Open Anyway**.

macOS does not block the app when you install it with `curl`.

## Install on Linux

You need an x86_64 computer with glibc 2.35 or later, as on Ubuntu 22.04, a Vulkan driver and `libxkbcommon-x11`. On Ubuntu, `sudo apt install mesa-vulkan-drivers libxkbcommon-x11-0` installs both. Then run this command in a terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/Jaeyong-Cho/taskfactory/release/install.sh | bash
```

[`install.sh`](install.sh) puts the latest release in `~/.local/bin/taskfactory` and adds it to the application menu. To update the app, use the [button in the app](#updates), or quit it and run the command again.

## Install on Windows

1. Download `taskfactory-windows-x64-setup.exe` from the [latest release](https://github.com/Jaeyong-Cho/taskfactory/releases/latest).
2. Run it. If Windows warns about an unknown publisher, click **More info**, then **Run anyway**. The program is not signed.

It puts the app in `%LOCALAPPDATA%\Programs\taskfactory\taskfactory.exe` and adds it to the Start menu. It needs no administrator rights. To remove the app, use **Settings > Apps > Installed apps**.

To update the app, use the [button in the app](#updates), or run a newer setup program. An update always installs to that directory, so an exe downloaded elsewhere stays behind and can be deleted.

### Install with PowerShell

This command puts the latest release in the same directory and in the Start menu, but not in the installed apps:

```powershell
curl.exe -fsSL https://raw.githubusercontent.com/Jaeyong-Cho/taskfactory/release/install.ps1 | Out-String | iex
```

You can also download `taskfactory-windows-x64.exe` from the [latest release](https://github.com/Jaeyong-Cho/taskfactory/releases/latest) and run it without installing.

The app shows the tasks of this computer right away. SSH hosts are optional, see [SSH hosts](#ssh-hosts).

To build the app on Windows, set `TASK_EXE` to the absolute path of a `task.exe` from the [releases of taskwarrior-powershell](https://github.com/Jaeyong-Cho/taskwarrior-powershell/releases).
