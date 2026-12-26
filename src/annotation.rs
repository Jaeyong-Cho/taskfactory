//! Turns the text of an annotation into Markdown that shows its images. Independent of GPUI.

use std::path::{Path, PathBuf};

use url::Url;

const IMAGE_EXTENSIONS: [&str; 9] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "svg",
];

/// The annotation as Markdown. A line that is only an image, or only the path of one, becomes
/// an image that links to itself, so that a click opens it.
pub fn markdown(text: &str) -> String {
    let mut in_code = false;
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with("```") {
                in_code = !in_code;
            }
            if in_code {
                return line.to_owned();
            }
            if is_image_path(trimmed) {
                // Shown when the image cannot be, where a whole path would be cut short.
                let name = escape(trimmed.rsplit('/').next().unwrap_or(trimmed));
                let path = escape(trimmed);
                return format!("[![{name}](<{path}>)](<{path}>)");
            }
            match image_target(trimmed) {
                Some(target) => format!("[{trimmed}]({target})"),
                None => line.to_owned(),
            }
        })
        .collect();
    // Markdown joins the lines of a paragraph unless they end in two spaces.
    lines.join("  \n")
}

/// The file that a link or an image points to, unless it points to the web.
pub fn local_path(target: &str, home: Option<&Path>) -> Option<PathBuf> {
    if let Some(rest) = target.strip_prefix("~/") {
        return Some(home?.join(rest));
    }
    if target.starts_with("file://") {
        return Url::parse(target).ok()?.to_file_path().ok();
    }
    Path::new(target).is_absolute().then(|| target.into())
}

fn is_image_path(line: &str) -> bool {
    ["/", "~/", "file://"]
        .iter()
        .any(|start| line.starts_with(start))
        && Path::new(line)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| IMAGE_EXTENSIONS.contains(&extension.to_lowercase().as_str()))
}

/// What is in the parentheses of a line that is only `![…](…)`.
fn image_target(line: &str) -> Option<&str> {
    let (_, target) = line
        .strip_prefix("![")?
        .strip_suffix(')')?
        .split_once("](")?;
    // Another image or link follows on the line.
    (!target.contains("](")).then_some(target)
}

/// `text` with nothing in it that Markdown would interpret.
fn escape(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            c.is_ascii_punctuation()
                .then_some('\\')
                .into_iter()
                .chain([c])
        })
        .collect()
}
