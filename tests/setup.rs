//! The install script, and the commands that open a terminal to run it. Nothing is installed:
//! `task` and `ssh` are stand-ins, and `HOME` is a temporary directory.
#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use taskfactory::setup::{Platform, Setup};
use tempfile::TempDir;

/// A computer that has `task` and package managers that only record that they ran.
struct Computer(TempDir);

impl Computer {
    fn new() -> Self {
        let computer = Self(tempfile::tempdir().unwrap());
        fs::create_dir(computer.0.path().join("home")).unwrap();
        fs::create_dir(computer.0.path().join("bin")).unwrap();
        computer.program("task", "exit 0");
        for manager in ["brew", "apt-get", "dnf", "pacman", "zypper", "apk", "sudo"] {
            computer.program(manager, "echo \"$0\" >> \"$HOME/../installed\"");
        }
        computer
    }

    fn program(&self, name: &str, body: &str) {
        write_script(&self.0.path().join("bin").join(name), body);
    }

    fn path(&self, name: &str) -> std::path::PathBuf {
        self.0.path().join(name)
    }

    /// Runs `script` with `sh`, with no terminal to wait at.
    fn run(&self, script: &str) {
        let status = Command::new("/bin/sh")
            .args(["-c", script])
            .env_clear()
            .env("HOME", self.path("home"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
    }
}

/// An executable shell script at `path`. Another process writes it: were it open for writing here,
/// a program that another test starts meanwhile would inherit it, and Linux refuses to run it.
fn write_script(path: &Path, body: &str) {
    let status = Command::new("/bin/sh")
        .args([
            "-c",
            r#"printf '#!/bin/sh\n%s\n' "$2" >"$1" && chmod 755 "$1""#,
            "sh",
        ])
        .arg(path)
        .arg(body)
        .status()
        .unwrap();
    assert!(status.success(), "{status}");
}

const SCRIPT: &str = include_str!("../assets/install-task.sh");

#[test]
fn installs_nothing_where_task_is_and_makes_a_taskrc_once() {
    let computer = Computer::new();
    let taskrc = computer.path("home/.taskrc");

    computer.run(SCRIPT);

    assert_eq!(fs::read(&taskrc).unwrap(), b"");
    fs::write(&taskrc, "data.location=elsewhere\n").unwrap();
    computer.run(SCRIPT);
    assert_eq!(fs::read(&taskrc).unwrap(), b"data.location=elsewhere\n");
    assert!(!computer.path("installed").exists());
}

#[test]
fn leaves_a_taskrc_in_the_configuration_directory_be() {
    let computer = Computer::new();
    fs::create_dir_all(computer.path("home/.config/task")).unwrap();
    fs::write(computer.path("home/.config/task/taskrc"), "").unwrap();

    computer.run(SCRIPT);

    assert!(!computer.path("home/.taskrc").exists());
}

#[test]
fn the_script_and_any_host_survive_both_shells() {
    for platform in [Platform::MacOs, Platform::Linux] {
        let computer = Computer::new();
        // As `ssh` does, has a shell run the words after the host.
        computer.program(
            "ssh",
            "printf '%s' \"$3\" > \"$HOME/../host\"\nshift 3\nexec sh -c \"$*\"",
        );
        let host = "a'; touch \"$HOME/../run\" #$(touch \"$HOME/../run\")";
        let setup = Setup::new(Some(host.into()), true);

        let (_, script) = setup.script(platform, Path::new("/cache")).unwrap();
        computer.run(&script);

        assert_eq!(fs::read_to_string(computer.path("host")).unwrap(), host);
        assert!(!computer.path("run").exists());
        assert!(computer.path("home/.taskrc").exists());
    }
}

/// The program and arguments of `command`.
fn words(command: &Command) -> Vec<&str> {
    let words = [command.get_program()]
        .into_iter()
        .chain(command.get_args());
    words.map(|word| word.to_str().unwrap()).collect()
}

#[test]
fn opens_the_first_terminal_that_linux_has() {
    let setup = Setup::new(None, true);
    let (file, _) = setup.script(Platform::Linux, Path::new("/cache")).unwrap();
    let command = |installed: &[&str]| {
        setup.command(Platform::Linux, Some(&file), |name| {
            installed.contains(&name)
        })
    };

    let konsole = command(&["xterm", "konsole"]).unwrap();
    assert_eq!(
        words(&konsole),
        ["konsole", "-e", "sh", "/cache/install-task.sh"]
    );
    let none = command(&[]).unwrap_err().to_string();
    assert!(none.contains("sh '/cache/install-task.sh'"), "{none}");
}

#[test]
fn windows_runs_ssh_itself_without_batch_mode() {
    let setup = Setup::new(Some("me@host".into()), true);
    assert!(
        setup
            .script(Platform::Windows, Path::new("/cache"))
            .is_none()
    );

    let command = setup.command(Platform::Windows, None, |_| false).unwrap();

    let words = words(&command);
    assert_eq!(words[..4], ["ssh", "-t", "--", "me@host"]);
    assert!(words[4].starts_with("sh -c '"));
}

#[test]
fn notification_settings_are_offered_where_the_system_has_an_address_for_them() {
    let mac = "x-apple.systempreferences:com.apple.Notifications-Settings.extension\
               ?id=io.github.jaeyong-cho.taskfactory";
    assert_eq!(Platform::MacOs.notification_settings(), Some(mac));
    assert_eq!(
        Platform::Windows.notification_settings(),
        Some("ms-settings:notifications")
    );
    assert_eq!(Platform::Linux.notification_settings(), None);
}
