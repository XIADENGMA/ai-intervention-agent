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

/// `encodeURIComponent`: every byte but the 71 that JavaScript leaves alone becomes `%XX`, with
/// upper case hex, over the UTF-8 bytes of the text.
pub fn encode_uri_component(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(char::from(byte)),
            _ => {
                out.push('%');
                out.push(char::from(HEX[usize::from(byte >> 4)]));
                out.push(char::from(HEX[usize::from(byte & 0x0f)]));
            }
        }
    }
    out
}

/// The path of the locale file of `lang`, below the base of the locale files. The pseudo locale
/// lives in its own directory.
pub fn locale_path(lang: Lang) -> String {
    match lang {
        Lang::Pseudo => "/_pseudo/pseudo.json".to_owned(),
        other => format!("/{}.json", other.code()),
    }
}

/// `_localeUrlFor`: where the locale file of `lang` is served. `versions` maps a language code to
/// the version that the server wrote for the file. A language with a version, other than the empty
/// string, gets `v=<version>` so that a new file defeats the cache.
pub fn locale_url(
    base: &str,
    lang: Lang,
    versions: &std::collections::BTreeMap<String, String>,
) -> String {
    let url = format!("{base}{}", locale_path(lang));
    match versions
        .get(lang.code())
        .filter(|version| !version.is_empty())
    {
        None => url,
        Some(version) => {
            let joiner = if url.contains('?') { '&' } else { '?' };
            format!("{url}{joiner}v={}", encode_uri_component(version))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn uri_components_keep_the_unreserved_set_and_escape_the_rest_in_upper_case_hex() {
        assert_eq!(encode_uri_component("AZaz09-_.!~*'()"), "AZaz09-_.!~*'()");
        assert_eq!(
            encode_uri_component("a b/c?d=e&f#g"),
            "a%20b%2Fc%3Fd%3De%26f%23g"
        );
        assert_eq!(encode_uri_component("中"), "%E4%B8%AD");
        assert_eq!(encode_uri_component("é😀"), "%C3%A9%F0%9F%98%80");
        assert_eq!(encode_uri_component(""), "");
        assert_eq!(encode_uri_component("%"), "%25");
    }

    #[test]
    fn a_locale_file_has_its_path_and_the_pseudo_locale_its_own_directory() {
        assert_eq!(locale_path(Lang::En), "/en.json");
        assert_eq!(locale_path(Lang::ZhCn), "/zh-CN.json");
        assert_eq!(locale_path(Lang::ZhTw), "/zh-TW.json");
        assert_eq!(locale_path(Lang::Pseudo), "/_pseudo/pseudo.json");
    }

    #[test]
    fn a_version_is_added_only_when_the_server_gave_one() {
        let mut versions = BTreeMap::new();
        versions.insert("zh-CN".to_owned(), "abc123".to_owned());
        versions.insert("en".to_owned(), String::new());
        assert_eq!(
            locale_url("/static/locales", Lang::ZhCn, &versions),
            "/static/locales/zh-CN.json?v=abc123"
        );
        assert_eq!(
            locale_url("/static/locales", Lang::En, &versions),
            "/static/locales/en.json"
        );
        assert_eq!(
            locale_url("/static/locales", Lang::ZhTw, &versions),
            "/static/locales/zh-TW.json"
        );
        versions.insert("pseudo".to_owned(), "a b".to_owned());
        assert_eq!(
            locale_url("/static/locales", Lang::Pseudo, &versions),
            "/static/locales/_pseudo/pseudo.json?v=a%20b"
        );
        // A base that already has a query takes the version with `&`, as the script does.
        assert_eq!(
            locale_url("/x?y=1", Lang::ZhCn, &versions),
            "/x?y=1/zh-CN.json&v=abc123"
        );
    }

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
