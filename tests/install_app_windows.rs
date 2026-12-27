//! Runs the script that installs the app, with a directory as the release and as the user's, so
//! that this computer stays as it is.
#![cfg(windows)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use taskfactory::setup::powershell;

const SCRIPT: &str = include_str!("../install.ps1");
const RELEASES: &str = "https://github.com/Jaeyong-Cho/taskfactory/releases/latest/download";
const ASSET: &str = "taskfactory-windows-x64.exe";
const PROGRAM: &str = r"Programs\taskfactory\taskfactory.exe";

/// Installs from `release` for the user whose directories are in `user`.
fn install(release: &Path, user: &Path) -> Output {
    assert!(SCRIPT.contains(RELEASES));
    let url = format!("file:///{}", release.display()).replace('\\', "/");
    powershell(&SCRIPT.replace(RELEASES, &url))
        .env("LOCALAPPDATA", user)
        .env("APPDATA", user)
        .output()
        .unwrap()
}

fn assert_installs(release: &Path, user: &Path, content: &[u8]) {
    fs::write(release.join(ASSET), content).unwrap();
    let output = install(release, user);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read(user.join(PROGRAM)).unwrap(), content);
}

#[test]
fn installs_the_release_and_replaces_it() {
    let release = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();

    assert_installs(release.path(), user.path(), b"first");
    let link = r"Microsoft\Windows\Start Menu\Programs\taskfactory.lnk";
    assert!(user.path().join(link).is_file());

    assert_installs(release.path(), user.path(), b"second");
}

#[test]
fn replaces_an_app_that_runs_in_two_versions() {
    let release = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    let root = std::env::var("SystemRoot").unwrap();
    let ping = fs::read(Path::new(&root).join(r"System32\PING.EXE")).unwrap();
    let start = || {
        assert_installs(release.path(), user.path(), &ping);
        Command::new(user.path().join(PROGRAM))
            .args(["-n", "60", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut apps = [start(), start()];

    assert_installs(release.path(), user.path(), b"new");

    for app in &mut apps {
        let ran = app.try_wait().unwrap();
        app.kill().unwrap();
        app.wait().unwrap();
        assert_eq!(ran, None, "the app must run while it is replaced");
    }
}

#[test]
fn a_failed_download_leaves_the_app_as_it_was() {
    let release = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    assert_installs(release.path(), user.path(), b"first");
    fs::remove_file(release.path().join(ASSET)).unwrap();

    let output = install(release.path(), user.path());

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(said.trim().lines().count(), 1, "{said}");
    assert_eq!(fs::read(user.path().join(PROGRAM)).unwrap(), b"first");
}
