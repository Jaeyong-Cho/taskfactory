//! The file that keeps the panel widths from one run to the next.

use std::fs;

use taskfactory::layout::Layout;

#[test]
fn saved_widths_load_again_from_a_directory_that_was_not_there() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("taskfactory").join("layout.toml");
    let layout = Layout {
        side_width: Some(260.),
        detail_width: Some(512.5),
    };

    layout.save(&file).unwrap();

    assert_eq!(Layout::load(&file), layout);
}

#[test]
fn a_missing_or_malformed_file_remembers_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("layout.toml");

    assert_eq!(Layout::load(&file), Layout::default());
    fs::write(&file, "side_width = wide\n").unwrap();
    assert_eq!(Layout::load(&file), Layout::default());
}

#[test]
fn one_width_alone_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("layout.toml");

    fs::write(&file, "detail_width = 500.0\n").unwrap();

    let layout = Layout {
        side_width: None,
        detail_width: Some(500.),
    };
    assert_eq!(Layout::load(&file), layout);
}
