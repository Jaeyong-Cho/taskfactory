use std::path::{Path, PathBuf};

use taskfactory::annotation::{local_path, markdown};

#[test]
fn a_line_that_is_the_path_of_an_image_becomes_an_image_that_opens() {
    assert_eq!(
        markdown("before\n ~/My shots/a_(1).PNG\nafter"),
        concat!(
            "before  \n",
            r"[![a\_\(1\)\.PNG](<\~\/My shots\/a\_\(1\)\.PNG>)](<\~\/My shots\/a\_\(1\)\.PNG>)",
            "  \nafter"
        )
    );
}

#[test]
fn a_markdown_image_on_its_own_line_opens_too() {
    assert_eq!(
        markdown("![shot](</a b.png>)"),
        "[![shot](</a b.png>)](</a b.png>)"
    );
}

#[test]
fn other_text_only_keeps_its_line_breaks() {
    for line in [
        "see /tmp/a.png for it",
        "/tmp/notes.txt",
        "a.png",
        "https://example.com/a.png",
        "[![a](/a.png)](/b.png)",
        "![a](/a.png) ![b](/b.png)",
    ] {
        assert_eq!(markdown(line), line);
    }
    assert_eq!(markdown("one\ntwo"), "one  \ntwo");
}

#[test]
fn code_is_left_as_written() {
    let code = "```\n/tmp/a.png\n```";
    assert_eq!(markdown(code), code.replace('\n', "  \n"));
}

#[test]
fn only_files_have_a_local_path() {
    let home = Some(Path::new("/home/me"));
    let path = |target| local_path(target, home);
    assert_eq!(path("~/a b.png"), Some(PathBuf::from("/home/me/a b.png")));
    assert_eq!(path("https://example.com/a.png"), None);
    assert_eq!(path("a.png"), None);
    assert_eq!(local_path("~/a.png", None), None);
}

#[cfg(unix)]
#[test]
fn an_absolute_path_and_a_file_url_have_a_local_path() {
    let shot = Some(PathBuf::from("/tmp/a b.png"));
    assert_eq!(local_path("/tmp/a b.png", None), shot);
    assert_eq!(local_path("file:///tmp/a%20b.png", None), shot);
}
