//! Finds a newer release and installs it. Independent of GPUI.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::str::FromStr;

use crate::setup::Platform;

const REPOSITORY: &str = "https://github.com/Jaeyong-Cho/taskfactory";

/// A release's `major.minor.patch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u64, u64, u64);

impl Version {
    /// That of the running app.
    pub fn current() -> Self {
        env!("CARGO_PKG_VERSION")
            .parse()
            .expect("Cargo.toml holds a major.minor.patch version")
    }
}

impl FromStr for Version {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let mut parts = text.split('.').map(|part| part.parse().map_err(drop));
        let mut next = || parts.next().ok_or(())?;
        let version = Self(next()?, next()?, next()?);
        parts.next().is_none().then_some(version).ok_or(())
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The version of the release page `url`, if it is newer than `current`.
pub fn newer(current: Version, url: &str) -> Option<Version> {
    let (_, version) = url.rsplit_once("/releases/tag/v")?;
    version.parse().ok().filter(|version| *version > current)
}

/// The latest release, if it is newer than the running app.
pub fn check() -> io::Result<Option<Version>> {
    let discard = match Platform::current() {
        Platform::Windows => {
            // What a previous update set aside, which could not be removed while it ran.
            let _ = fs::remove_file(std::env::current_exe()?.with_extension("old"));
            "NUL"
        }
        Platform::MacOs | Platform::Linux => "/dev/null",
    };
    // Where this redirects to names the latest release.
    let url = run(Command::new("curl")
        .args(["-fsS", "--max-time", "30", "-o", discard])
        .args(["-w", "%{redirect_url}"])
        .arg(format!("{REPOSITORY}/releases/latest")))?;
    Ok(newer(Version::current(), &url))
}

/// Installs the release and returns the path to restart the app from.
pub fn install(version: Version) -> io::Result<PathBuf> {
    let platform = Platform::current();
    if platform == Platform::Windows {
        let exe = std::env::current_exe()?;
        let new = exe.with_extension("new");
        run(Command::new("curl")
            .args(["-fsSL", "--speed-limit", "1", "--speed-time", "60", "-o"])
            .arg(&new)
            .arg(format!(
                "{REPOSITORY}/releases/download/v{version}/taskfactory-windows-x64.exe"
            )))?;
        replace(&exe, &new)?;
        return Ok(exe);
    }
    let path = if platform == Platform::MacOs {
        "/Applications/taskfactory.app".into()
    } else {
        dirs::home_dir()
            .ok_or_else(|| io::Error::other("홈 디렉터리를 찾을 수 없습니다."))?
            .join(".local/bin/taskfactory")
    };
    let script =
        format!("https://raw.githubusercontent.com/Jaeyong-Cho/taskfactory/v{version}/install.sh");
    run(Command::new("bash")
        .args(["-c", r#"set -o pipefail; curl -fsSL "$0" | bash"#])
        .arg(script))?;
    Ok(path)
}

/// Puts `new` in the place of `exe`, which is kept with the extension `old`. Windows lets a
/// running exe be renamed, not overwritten.
pub fn replace(exe: &Path, new: &Path) -> io::Result<()> {
    let old = exe.with_extension("old");
    fs::rename(exe, &old)?;
    if let Err(error) = fs::rename(new, exe) {
        fs::rename(&old, exe)?;
        return Err(error);
    }
    Ok(())
}

/// What the command printed, or the last thing it said when it failed.
pub(crate) fn run(command: &mut Command) -> io::Result<String> {
    // The GUI has no console, so Windows would open one for the child.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(
        command,
        crate::refresh::CREATE_NO_WINDOW,
    );
    let output = command.output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // curl redraws its progress bar with `\r`.
        let said = stderr
            .split(['\r', '\n'])
            .map(str::trim)
            .rfind(|line| !line.is_empty());
        return Err(io::Error::other(
            said.map_or_else(|| output.status.to_string(), str::to_owned),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
