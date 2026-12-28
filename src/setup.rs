//! Opens a terminal that installs Taskwarrior where it is missing. Independent of GPUI.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;

use crate::language::{Language, tr};
use crate::refresh::quote;
use crate::update::run;

/// Sent whole over SSH, so that the host needs nothing of the app.
const SCRIPT: &str = include_str!("../assets/install-task.sh");

/// Installs `task.exe` for the terminals of a Windows computer that has none on the `PATH`.
pub const WINDOWS_SCRIPT: &str = include_str!("../assets/install-task.ps1");

#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// The terminals tried on Linux, in order, with what goes before the command to run.
const TERMINALS: [(&str, &[&str]); 8] = [
    ("xdg-terminal-exec", &[]),
    ("x-terminal-emulator", &["-e"]),
    ("gnome-terminal", &["--"]),
    ("ptyxis", &["--"]),
    ("konsole", &["-e"]),
    ("alacritty", &["-e"]),
    ("kitty", &[]),
    ("xterm", &["-e"]),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Linux,
    Windows,
}

impl Platform {
    /// The one the app runs on.
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    /// The address that opens the notification settings of the system. `None` on Linux, whose
    /// desktops share none.
    pub fn notification_settings(self) -> Option<&'static str> {
        match self {
            // Of the bundle that `scripts/bundle-macos.sh` builds, to open at the app's own.
            Self::MacOs => Some(
                "x-apple.systempreferences:com.apple.Notifications-Settings.extension\
                 ?id=io.github.jaeyong-cho.taskfactory",
            ),
            Self::Windows => Some("ms-settings:notifications"),
            Self::Linux => None,
        }
    }
}

/// The setting up of Taskwarrior on a machine that lacks it or its `.taskrc`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    /// The SSH host. `None` is this computer.
    host: Option<String>,
    /// Whether `task` is missing, not only the `.taskrc`.
    installs: bool,
}

impl Setup {
    pub fn new(host: Option<String>, installs: bool) -> Self {
        Self { host, installs }
    }

    pub fn installs(&self) -> bool {
        self.installs
    }

    /// The script that speaks the current language.
    fn install_script() -> String {
        let code = Language::current().code();
        SCRIPT.replacen("language=en", &format!("language={code}"), 1)
    }

    /// The arguments of `ssh` that run the script on `host`. Without `BatchMode`, so that
    /// passwords can be typed.
    fn ssh_args(host: &str) -> [String; 4] {
        // The login shell may not be a POSIX one.
        let line = format!("sh -c {}", quote(&Self::install_script()));
        ["-t".into(), "--".into(), host.into(), line]
    }

    /// The script to write before the terminal opens, and where in `directory`. `None` on
    /// Windows, which runs `ssh` itself and has no `task` of this computer to set up.
    pub fn script(&self, platform: Platform, directory: &Path) -> Option<(PathBuf, String)> {
        let name = match platform {
            // Terminal.app runs a `.command` file that is opened.
            Platform::MacOs => "install-task.command",
            Platform::Linux => "install-task.sh",
            Platform::Windows => return None,
        };
        let text = match &self.host {
            None => Self::install_script(),
            Some(host) => {
                let words = Self::ssh_args(host).map(|word| quote(&word));
                // The window would close on what `ssh` itself says.
                format!(
                    "#!/bin/sh\nssh {}\n[ $? != 255 ] || {{ printf '{}'; read -r _; }}\n",
                    words.join(" "),
                    tr("Press Enter to close.", "Enter 키를 누르면 닫습니다.")
                )
            }
        };
        Some((directory.join(name), text))
    }

    /// The command that opens the terminal. `file` is that of `script`, and `installed` tells
    /// whether a program is on the `PATH`.
    pub fn command(
        &self,
        platform: Platform,
        file: Option<&Path>,
        installed: impl Fn(&str) -> bool,
    ) -> io::Result<Command> {
        // Only Windows has no file.
        let Some(file) = file else {
            let mut command = Command::new("ssh");
            command.args(self.host.iter().flat_map(|host| Self::ssh_args(host)));
            return Ok(command);
        };
        Ok(match platform {
            Platform::MacOs => {
                let mut command = Command::new("open");
                command.arg(file);
                command
            }
            _ => {
                let Some((terminal, before)) = TERMINALS.iter().find(|(name, _)| installed(name))
                else {
                    let said = format!(
                        "{}\nsh {}",
                        tr(
                            "No terminal was found. Run this in a terminal yourself:",
                            "터미널을 찾을 수 없습니다. 터미널에서 직접 실행하세요:"
                        ),
                        quote(&file.to_string_lossy())
                    );
                    return Err(io::Error::new(io::ErrorKind::NotFound, said));
                };
                let mut command = Command::new(terminal);
                command.args(*before).arg("sh").arg(file);
                command
            }
        })
    }

    /// Opens a terminal window that runs the script. Waits for it to finish only on Windows, where
    /// the window closes on what `ssh` itself says. `directory` is where the script is written.
    pub fn open(&self, directory: &Path) -> io::Result<()> {
        let platform = Platform::current();
        let file = self.script(platform, directory);
        if let Some((path, text)) = &file {
            fs::create_dir_all(directory)?;
            fs::write(path, text)?;
            #[cfg(unix)]
            fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        }
        let path = file.as_ref().map(|(path, _)| path.as_path());
        let mut command = self.command(platform, path, on_path)?;
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NEW_CONSOLE);
        let mut child = command.spawn()?;
        match platform {
            // `open` returns at once, and says whether there was a terminal to open the file.
            Platform::MacOs => {
                let status = child.wait()?;
                if !status.success() {
                    return Err(io::Error::other(format!("open: {status}")));
                }
            }
            // A terminal may run as long as its window is open.
            Platform::Linux => {
                thread::spawn(move || child.wait());
            }
            Platform::Windows => {
                if child.wait()?.code() == Some(255) {
                    let host = self.host.as_deref().unwrap_or_default();
                    return Err(io::Error::other(tr(
                        format!(
                            "The SSH connection failed. Check that `ssh {host}` connects in a terminal."
                        ),
                        format!(
                            "SSH 접속에 실패했습니다. 터미널에서 `ssh {host}`로 접속되는지 확인하세요."
                        ),
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Makes `task` a command in the terminals of this Windows computer, unless it is one already.
/// Does nothing on other platforms.
pub fn install_on_path() -> io::Result<()> {
    if Platform::current() == Platform::Windows {
        run(&mut powershell(WINDOWS_SCRIPT))?;
    }
    Ok(())
}

/// Runs `script` in the PowerShell that every Windows has. A failure says why on one line.
pub fn powershell(script: &str) -> Command {
    // With the TLS 1.2 that GitHub asks for, which an old PowerShell leaves off.
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
try {{
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
{script}
}}
catch {{
    # On one line, since the app shows the last one.
    [Console]::Error.WriteLine(($_.Exception.Message -replace '\s+', ' '))
    exit 1
}}"#
    );
    let mut command = Command::new("powershell.exe");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        // That of a PowerShell 7 which started the app would hide the modules of this one.
        .env_remove("PSModulePath");
    command
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}
