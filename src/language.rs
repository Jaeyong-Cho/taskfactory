//! The language the app speaks. Independent of GPUI.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

/// Whether the language is Korean, for the whole process.
static KOREAN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "en")]
    English,
    #[serde(rename = "ko")]
    Korean,
}

impl Language {
    /// The one that `tr` picks.
    pub fn current() -> Self {
        if KOREAN.load(Ordering::Relaxed) {
            Self::Korean
        } else {
            Self::English
        }
    }

    /// Makes it the one that `tr` picks from now on.
    pub fn select(self) {
        KOREAN.store(self == Self::Korean, Ordering::Relaxed);
    }

    /// The one to start with on this computer.
    pub fn system() -> Self {
        sys_locale::get_locale().map_or(Self::English, |locale| Self::of_locale(&locale))
    }

    /// Korean for a Korean locale such as `ko-KR`, English for any other.
    pub fn of_locale(locale: &str) -> Self {
        match locale.split(['-', '_']).next() {
            Some("ko") => Self::Korean,
            _ => Self::English,
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::English => Self::Korean,
            Self::Korean => Self::English,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Korean => "ko",
        }
    }
}

/// The text in the current language.
pub fn tr<T>(english: T, korean: T) -> T {
    match Language::current() {
        Language::English => english,
        Language::Korean => korean,
    }
}
