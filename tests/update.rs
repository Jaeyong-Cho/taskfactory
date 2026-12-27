use std::fs;

use taskfactory::update::{Version, newer, replace};

fn version(text: &str) -> Version {
    text.parse().unwrap()
}

fn release(tag: &str) -> String {
    format!("https://github.com/Jaeyong-Cho/taskfactory/releases/tag/{tag}")
}

#[test]
fn a_newer_release_is_an_update() {
    for (current, latest) in [("0.3.0", "0.3.1"), ("0.9.0", "0.10.0"), ("0.9.9", "1.0.0")] {
        let found = newer(version(current), &release(&format!("v{latest}")));
        assert_eq!(
            found.map(|found| found.to_string()).as_deref(),
            Some(latest)
        );
    }
}

#[test]
fn an_equal_or_older_release_is_no_update() {
    for tag in ["v0.3.0", "v0.2.9"] {
        assert_eq!(newer(version("0.3.0"), &release(tag)), None, "{tag}");
    }
}

#[test]
fn an_unreadable_address_is_no_update() {
    for url in [
        "",
        "https://github.com/Jaeyong-Cho/taskfactory/releases",
        &release("v1.0"),
        &release("v1.0.0.0"),
        &release("vnext"),
    ] {
        assert_eq!(newer(version("0.3.0"), url), None, "{url}");
    }
}

#[test]
fn replace_puts_the_new_file_in_place_and_keeps_the_old_one() {
    let directory = tempfile::tempdir().unwrap();
    let exe = directory.path().join("app.exe");
    let new = directory.path().join("app.new");
    fs::write(&exe, "old").unwrap();
    fs::write(&new, "new").unwrap();

    replace(&exe, &new).unwrap();

    assert_eq!(fs::read_to_string(&exe).unwrap(), "new");
    let kept = fs::read_to_string(exe.with_extension("old")).unwrap();
    assert_eq!(kept, "old");
}

#[test]
fn a_failed_replace_leaves_the_file_as_it_was() {
    let directory = tempfile::tempdir().unwrap();
    let exe = directory.path().join("app.exe");
    fs::write(&exe, "old").unwrap();

    assert!(replace(&exe, &directory.path().join("app.new")).is_err());

    assert_eq!(fs::read_to_string(&exe).unwrap(), "old");
}
