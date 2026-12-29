//! The file that keeps the panel widths, the window size, the view of the Tasks and the choices of
//! the settings menu from one run to the next.

use std::fs;

use taskfactory::language::Language;
use taskfactory::layout::{Layout, WindowSize};
use taskfactory::timeline::Scale;

#[test]
fn saved_widths_load_again_from_a_directory_that_was_not_there() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("taskfactory").join("layout.toml");
    let layout = Layout {
        side_width: Some(260.),
        detail_width: Some(512.5),
        language: Some(Language::Korean),
        window: WindowSize::Maximized,
        alerts_off: true,
        timeline: true,
        scale: Scale::Month,
    };

    layout.save(&file).unwrap();

    assert_eq!(Layout::load(&file), layout);
}

#[test]
fn every_window_size_loads_again() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("layout.toml");
    let windowed = WindowSize::Windowed {
        width: 1200.,
        height: 800.5,
    };

    for window in [WindowSize::Maximized, WindowSize::Fullscreen, windowed] {
        let layout = Layout {
            side_width: Some(260.),
            detail_width: None,
            language: Some(Language::English),
            window,
            alerts_off: false,
            timeline: false,
            scale: Scale::Hour,
        };

        layout.save(&file).unwrap();

        assert_eq!(Layout::load(&file), layout);
    }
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
fn one_width_alone_from_a_file_without_a_window_size_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("layout.toml");

    fs::write(&file, "detail_width = 500.0\n").unwrap();

    let layout = Layout {
        side_width: None,
        detail_width: Some(500.),
        language: None,
        window: WindowSize::Maximized,
        alerts_off: false,
        timeline: false,
        scale: Scale::Day,
    };
    assert_eq!(Layout::load(&file), layout);
}
