//! Runs the script that installs `task.exe` on the `PATH`, with stand-ins for what it would find
//! and download, so that this computer stays as it is.
#![cfg(windows)]

use std::process::Output;

use taskfactory::setup::{WINDOWS_SCRIPT, powershell};

const NO_TASK: &str = "function Get-Command { }";
const HAS_TASK: &str = "function Get-Command { 'task' }";

fn run(found: &str, installer: &str) -> Output {
    // A function stands in for a cmdlet, but not for an alias such as `irm`, which would run the
    // real installer.
    assert!(WINDOWS_SCRIPT.contains(" Invoke-RestMethod '"));
    let script =
        format!("{found}\nfunction Invoke-RestMethod {{ \"{installer}\" }}\n{WINDOWS_SCRIPT}");
    powershell(&script).output().unwrap()
}

#[test]
fn installs_only_where_the_path_has_no_task() {
    let installer = "[Console]::Write('installed')";
    let output = run(NO_TASK, installer);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"installed");

    let output = run(HAS_TASK, installer);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"");
}

#[test]
fn a_failed_installation_says_why_on_one_line() {
    let output = run(NO_TASK, "throw '연결`n실패'");
    assert_eq!(output.status.code(), Some(1));
    let said = String::from_utf8(output.stderr).unwrap();
    assert_eq!(said.trim_start_matches('\u{feff}').trim(), "연결 실패");
}
