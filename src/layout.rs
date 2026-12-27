//! What the app remembers of its window from one run to the next. Independent of GPUI.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The widths of the panels. `None` for one the user has not set.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub side_width: Option<f32>,
    pub detail_width: Option<f32>,
}

impl Layout {
    /// The default when `file` is missing, unreadable or malformed: losing a width is harmless.
    pub fn load(file: &Path) -> Layout {
        fs::read_to_string(file)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Creates the directory of `file` when it is not there.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        if let Some(directory) = file.parent() {
            fs::create_dir_all(directory)?;
        }
        fs::write(file, toml::to_string(self).map_err(io::Error::other)?)
    }
}
