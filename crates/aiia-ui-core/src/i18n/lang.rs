//! Which language the page speaks: the names it knows, the direction of the text, and the order
//! in which it looks for a choice.

use crate::jscompat;

/// The language of the texts that every other language falls back to.
pub const DEFAULT_LANG: &str = "en";

/// The `localStorage` key that holds the language that the user chose. `detect_lang` reads it.
pub const SAVED_LANG_KEY: &str = "aiia_i18n_lang";

/// The `localStorage` key where `setLang` writes the language on screen, so that `offline.html`,
/// which cannot ask the server, shows the same one.
pub const PAGE_LANG_KEY: &str = "aiia-page-language";

/// Port of `normalizeLang`. Every text becomes one of `en`, `zh-CN`, `zh-TW` or `pseudo`.
///
/// The text is trimmed and lower cased first. `pseudo`, `xx-ac` and `xx` are the test locale. Any
/// text that starts with `zh` is Chinese, and it is the traditional form for `zh-tw`, `zh-hk`,
/// `zh-mo`, `zh-hant` and `zh-hant-...`. Any other text that starts with `en` is English, and
/// everything else is the default. An empty text is the default too.
pub fn normalize_lang(raw: &str) -> &'static str {
    let s = jscompat::to_lower_case(jscompat::trim(raw));
    if matches!(s.as_str(), "pseudo" | "xx-ac" | "xx") {
        return "pseudo";
    }
    if s.starts_with("zh") {
        if matches!(s.as_str(), "zh-tw" | "zh-hk" | "zh-mo" | "zh-hant")
            || s.starts_with("zh-hant-")
        {
            return "zh-TW";
        }
        return "zh-CN";
    }
    if s.starts_with("en") {
        return "en";
    }
    DEFAULT_LANG
}

/// Port of `langToDir`: `rtl` for a language that is written from right to left, else `ltr`.
///
/// The old code tests `^(ar|fa|he|iw|ps|ur|yi|ug|ckb|ku|dv|sd)(-|$)` without regard to case. The
/// flag has no `u`, so only the ASCII letters fold. Every language that `normalize_lang` gives is
/// `ltr`, so the page never sees `rtl`.
pub fn lang_to_dir(lang: &str) -> &'static str {
    const RTL: [&str; 12] = [
        "ar", "fa", "he", "iw", "ps", "ur", "yi", "ug", "ckb", "ku", "dv", "sd",
    ];
    let lower = lang.to_ascii_lowercase();
    for code in RTL {
        if let Some(tail) = lower.strip_prefix(code)
            && (tail.is_empty() || tail.starts_with('-'))
        {
            return "rtl";
        }
    }
    "ltr"
}

/// The places where the page can find a language, in the order that `detectLang` asks them. A
/// source that is not there, or that failed to answer, is `None`.
#[derive(Debug, Clone, Copy, Default)]
pub struct LangSources<'a> {
    /// The `lang` parameter of the address.
    pub query: Option<&'a str>,
    /// `localStorage` under [`SAVED_LANG_KEY`].
    pub saved: Option<&'a str>,
    /// `window.__AIIA_I18N_LANG`, which the server writes into the page. A value that is not a
    /// text goes in as its text.
    pub page_default: Option<&'a str>,
    /// `navigator.language`.
    pub navigator: Option<&'a str>,
}

/// Port of `detectLang`: the first source that has a text, normalized, or the default. An empty
/// text counts as not there.
pub fn detect_lang(sources: &LangSources<'_>) -> &'static str {
    for source in [
        sources.query,
        sources.saved,
        sources.page_default,
        sources.navigator,
    ] {
        if let Some(value) = source
            && !value.is_empty()
        {
            return normalize_lang(value);
        }
    }
    DEFAULT_LANG
}
