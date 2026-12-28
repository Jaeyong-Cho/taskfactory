use std::fs;
use std::path::Path;

use taskfactory::preview::{Preview, read};

fn preview_of(name: &str, contents: &[u8]) -> Option<Preview> {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join(name);
    fs::write(&file, contents).unwrap();
    read(&file)
}

#[test]
fn an_image_is_known_by_its_extension() {
    for name in ["a.png", "a.JPeG", "a.svg"] {
        assert!(matches!(preview_of(name, b"\0"), Some(Preview::Image)));
    }
}

#[test]
fn utf_8_is_shown_as_text() {
    assert!(matches!(
        preview_of("a.log", "one\n둘".as_bytes()),
        Some(Preview::Text(text)) if text == "one\n둘"
    ));
}

#[test]
fn markdown_is_known_by_its_extension() {
    for name in ["a.md", "a.Markdown"] {
        assert!(matches!(
            preview_of(name, b"# a"),
            Some(Preview::Markdown(text)) if text == "# a"
        ));
    }
    assert!(preview_of("a.md", b"a\0b").is_none());
    assert!(preview_of("a.md", b"\xff").is_none());
    assert!(preview_of("a.md", &vec![b'a'; 1024 * 1024 + 1]).is_none());
}

#[test]
fn what_is_not_text_is_not_shown() {
    assert!(preview_of("a.bin", b"a\0b").is_none());
    assert!(preview_of("a.pdf", b"%PDF\xff").is_none());
    assert!(preview_of("a.log", &vec![b'a'; 1024 * 1024 + 1]).is_none());
}

#[test]
fn only_a_file_is_shown() {
    let directory = tempfile::tempdir().unwrap();
    let images = directory.path().join("a.png");
    fs::create_dir(&images).unwrap();
    assert!(read(&images).is_none());
    assert!(read(directory.path()).is_none());
    assert!(read(Path::new("no such file")).is_none());
}
