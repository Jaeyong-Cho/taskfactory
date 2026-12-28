//! Turns the text of an annotation into Markdown that shows its images. Independent of GPUI.

use std::path::Path;

use percent_encoding::percent_decode_str;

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

/// The path, on the Source's computer, of the file that a link or an image points to. `None` if
/// it points to the web. Starts with `/` or `~/`.
pub fn file_path(target: &str) -> Option<String> {
    let path = match target.strip_prefix("file://") {
        Some(rest) => percent_decode_str(rest).decode_utf8().ok()?.into_owned(),
        None => target.to_owned(),
    };
    (path.starts_with('/') || path.starts_with("~/")).then_some(path)
}

/// Like `file_path`, for a target in the document at `document` on the Source's computer, from
/// whose directory a relative target starts. `None` also for a `#fragment` of the document.
pub fn linked_path(document: &str, target: &str) -> Option<String> {
    if let Some(path) = file_path(target) {
        return Some(path);
    }
    let relative = target.split('#').next().unwrap_or_default();
    if relative.is_empty() || has_scheme(relative) {
        return None;
    }
    // Joined as text, since the computer of the Source may separate differently from this one.
    let (directory, _) = document.rsplit_once('/')?;
    let relative = percent_decode_str(relative).decode_utf8().ok()?;
    Some(format!("{directory}/{relative}"))
}

/// Whether the target starts as a URL does, such as `https:` or `mailto:`.
fn has_scheme(target: &str) -> bool {
    target.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    })
}

/// Whether the name of the file says that it is an image.
pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| IMAGE_EXTENSIONS.contains(&extension.to_lowercase().as_str()))
}

fn is_image_path(line: &str) -> bool {
    file_path(line).is_some() && is_image(Path::new(line))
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
