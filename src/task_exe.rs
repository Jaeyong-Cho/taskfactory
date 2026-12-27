//! The `task.exe` that the Windows app carries, so that nothing needs installing there.

use std::fs;
use std::io;
use std::path::Path;

/// That of https://github.com/Jaeyong-Cho/taskwarrior-powershell. The build needs `TASK_EXE`, its
/// absolute path.
const TASK: &[u8] = include_bytes!(env!("TASK_EXE"));

/// Puts it at `path`, unless it is there already.
pub fn unpack(path: &Path) -> io::Result<()> {
    if fs::read(path).is_ok_and(|bytes| bytes == TASK) {
        return Ok(());
    }
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    // Another window of the app never finds half of it.
    let new = path.with_extension("new");
    fs::write(&new, TASK)?;
    fs::rename(new, path)
}
