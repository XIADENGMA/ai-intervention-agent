//! The languages of the page, and how a raw string becomes one.
//!
//! Replaces `normalizeLang` and `detectLang` of `i18n.js`. The page has three languages and a
//! pseudo locale for tests. Any other string falls back to English.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lang {
    En,
    ZhCn,
    ZhTw,
    Pseudo,
}

impl Lang {
    pub const DEFAULT: Self = Self::En;
    pub const ALL: [Self; 4] = [Self::En, Self::ZhCn, Self::ZhTw, Self::Pseudo];

    /// The code that the page writes to `<html lang>`, to `localStorage` and into URLs.
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::Pseudo => "pseudo",
        }
    }

    /// The text direction written to `<html dir>`. `i18n.js` knows a list of right-to-left
    /// languages, and none of the four languages of the page is on it.
    pub const fn dir(self) -> &'static str {
        "ltr"
    }

    /// The language whose code is exactly `code`, for example `zh-CN`. Use [`normalize`] for a
    /// string that a user or a browser wrote.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|lang| lang.code() == code)
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// `String.prototype.trim` of JavaScript. Its list of space characters is not the one of
/// `str::trim`: it has the byte order mark `U+FEFF` and has no `U+0085`.
fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| {
        matches!(
            c,
            '\u{9}'..='\u{d}'
                | ' '
                | '\u{a0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
        )
    })
}

/// `normalizeLang`: trim, lower-case, then match the prefix.
///
/// `pseudo`, `xx` and `xx-ac` give the pseudo locale. Anything that starts with `zh` is Chinese:
/// the traditional script and the regions Taiwan, Hong Kong and Macao give `zh-TW`, the rest
/// gives `zh-CN`. Everything else, `en` included, gives English.
pub fn normalize(raw: &str) -> Lang {
    let lower = js_trim(raw).to_lowercase();
    if matches!(lower.as_str(), "pseudo" | "xx-ac" | "xx") {
        return Lang::Pseudo;
    }
    if lower.starts_with("zh") {
        let traditional = matches!(lower.as_str(), "zh-tw" | "zh-hk" | "zh-mo" | "zh-hant")
            || lower.starts_with("zh-hant-");
        return if traditional { Lang::ZhTw } else { Lang::ZhCn };
    }
    Lang::DEFAULT
}

/// What the page knows about the language of the visitor, in the order that `detectLang` asks.
/// An empty string counts as absent, as it does in the script.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hints<'a> {
    /// The `lang` parameter of the page address.
    pub query: Option<&'a str>,
    /// `localStorage["aiia_i18n_lang"]`.
    pub stored: Option<&'a str>,
    /// `window.__AIIA_I18N_LANG`.
    pub global: Option<&'a str>,
    /// `navigator.language`.
    pub navigator: Option<&'a str>,
}

/// `detectLang`: the first hint that is not empty, normalized. English when there is none.
pub fn detect(hints: &Hints<'_>) -> Lang {
    [hints.query, hints.stored, hints.global, hints.navigator]
        .into_iter()
        .flatten()
        .find(|hint| !hint.is_empty())
        .map_or(Lang::DEFAULT, normalize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_languages_have_their_codes_and_all_read_left_to_right() {
        let codes: Vec<&str> = Lang::ALL.iter().map(|lang| lang.code()).collect();
        assert_eq!(codes, ["en", "zh-CN", "zh-TW", "pseudo"]);
        assert!(Lang::ALL.iter().all(|lang| lang.dir() == "ltr"));
        assert_eq!(Lang::from_code("zh-TW"), Some(Lang::ZhTw));
        assert_eq!(Lang::from_code("zh-tw"), None);
        assert_eq!(Lang::ZhCn.to_string(), "zh-CN");
    }

    #[test]
    fn chinese_regions_and_scripts_pick_the_traditional_or_simplified_set() {
        for tag in [
            "zh-TW",
            "ZH-hk",
            " zh-Mo ",
            "zh-Hant",
            "zh-hant-HK",
            "zh-Hant-TW",
        ] {
            assert_eq!(normalize(tag), Lang::ZhTw, "{tag}");
        }
        for tag in [
            "zh",
            "zh-CN",
            "zh-Hans",
            "zh-SG",
            "zh-hans-cn",
            "zhx",
            "zh-hantx",
        ] {
            assert_eq!(normalize(tag), Lang::ZhCn, "{tag}");
        }
    }

    #[test]
    fn pseudo_has_three_names_and_everything_else_is_english() {
        for tag in ["pseudo", "PSEUDO", "xx", "xx-AC", "  xx  "] {
            assert_eq!(normalize(tag), Lang::Pseudo, "{tag}");
        }
        for tag in [
            "en", "en-GB", "english", "", "fr", "de-AT", "xx-bb", "pseudo2",
        ] {
            assert_eq!(normalize(tag), Lang::En, "{tag}");
        }
    }

    #[test]
    fn trim_follows_javascript_and_not_rust() {
        // `U+FEFF` is white space to JavaScript and not to Rust. `U+0085` is the other way round.
        assert_eq!(normalize("\u{feff}zh-TW\u{feff}"), Lang::ZhTw);
        assert_eq!(normalize("\u{85}zh-TW"), Lang::En);
        assert_eq!(normalize("\u{2028}zh\u{3000}"), Lang::ZhCn);
    }

    #[test]
    fn detect_takes_the_first_hint_that_is_not_empty() {
        let hints = Hints {
            query: Some(""),
            stored: Some("zh-TW"),
            global: Some("en"),
            navigator: Some("zh-CN"),
        };
        assert_eq!(detect(&hints), Lang::ZhTw);
        let hints = Hints {
            query: None,
            stored: None,
            global: Some(""),
            navigator: Some("zh-HK"),
        };
        assert_eq!(detect(&hints), Lang::ZhTw);
        assert_eq!(detect(&Hints::default()), Lang::En);
    }

    #[test]
    fn a_hint_that_is_not_a_language_ends_the_search_and_gives_english() {
        // `fr` is not empty, so the later `zh-CN` is never read.
        let hints = Hints {
            query: Some("fr"),
            navigator: Some("zh-CN"),
            ..Hints::default()
        };
        assert_eq!(detect(&hints), Lang::En);
    }
}
