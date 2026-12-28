//! What the app itself can show of an attachment. Independent of GPUI.

use std::fs;
use std::path::Path;

use crate::annotation::is_image;

/// The largest file shown as text. A longer one is slow to lay out.
const MAX_TEXT_BYTES: u64 = 1024 * 1024;

pub enum Preview {
    /// Drawn from the file itself.
    Image,
    Text(String),
    /// Text that can also be shown rendered.
    Markdown(String),
}

/// How to show the file. `None` if the app cannot, as for a directory or a binary file.
pub fn read(file: &Path) -> Option<Preview> {
    let metadata = fs::metadata(file).ok()?;
    if !metadata.is_file() {
        return None;
    }
    if is_image(file) {
        return Some(Preview::Image);
    }
    if metadata.len() > MAX_TEXT_BYTES {
        return None;
    }
    let text = String::from_utf8(fs::read(file).ok()?).ok()?;
    // Valid UTF-8, yet no text.
    if text.contains('\0') {
        return None;
    }
    let markdown = file.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
    });
    Some(if markdown {
        Preview::Markdown(text)
    } else {
        Preview::Text(text)
    })
}
