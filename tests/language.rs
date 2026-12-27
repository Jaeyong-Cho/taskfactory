//! The language of the texts. It holds for the whole process, so one test does all the switching.

use std::path::Path;

use taskfactory::language::Language;
use taskfactory::setup::{Platform, Setup};
use taskfactory::stats::{Period, format_duration};

#[test]
fn switching_changes_the_texts_of_the_app_and_of_the_install_script() {
    let texts = || {
        let duration = format_duration(chrono::Duration::minutes(90));
        let setup = Setup::new(None, true);
        let (_, script) = setup.script(Platform::Linux, Path::new("/cache")).unwrap();
        // Unlike the messages, which the script holds in both languages.
        let language = script.lines().find(|line| line.starts_with("language="));
        (Period::Day.name(), duration, language.map(str::to_owned))
    };
    let english = ("Daily", "1h 30m".to_owned(), Some("language=en".to_owned()));
    let korean = (
        "일별",
        "1시간 30분".to_owned(),
        Some("language=ko".to_owned()),
    );

    assert_eq!(texts(), english);
    Language::Korean.select();
    assert_eq!(texts(), korean);
    Language::English.select();
    assert_eq!(texts(), english);
}

#[test]
fn only_a_korean_locale_starts_in_korean() {
    for locale in ["ko", "ko-KR", "ko_KR"] {
        assert_eq!(Language::of_locale(locale), Language::Korean, "{locale}");
    }
    // `kok` is Konkani.
    for locale in ["en-US", "kok-IN", "ja-JP", ""] {
        assert_eq!(Language::of_locale(locale), Language::English, "{locale}");
    }
}
