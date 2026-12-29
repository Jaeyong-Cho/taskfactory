//! What the app remembers of its window from one run to the next. Independent of GPUI.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::language::Language;
use crate::timeline::Scale;

/// The size the window had when the app quit. Its position is not remembered.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowSize {
    #[default]
    Maximized,
    Fullscreen,
    Windowed {
        width: f32,
        height: f32,
    },
}

/// The widths of the panels and the language, `None` for one the user has not set, whether system
/// alerts are off, the size of the window, whether the Timeline shows in the table's place, and its
/// scale.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub side_width: Option<f32>,
    pub detail_width: Option<f32>,
    pub language: Option<Language>,
    #[serde(default)]
    pub alerts_off: bool,
    #[serde(default)]
    pub window: WindowSize,
    #[serde(default)]
    pub timeline: bool,
    #[serde(default)]
    pub scale: Scale,
}

impl Layout {
    /// The default when `file` is missing, unreadable or malformed: losing a size is harmless.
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
