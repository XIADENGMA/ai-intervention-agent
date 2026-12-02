//! Server-side message catalogs and language choice. Port of `i18n.py`.
//!
//! Three languages have a catalog: `en`, `zh-CN` and `zh-TW`. [`normalize_lang`] folds any tag
//! into one of them. [`detect_request_lang`] picks the language of a request from its
//! `Accept-Language` header and the `web_ui.language` setting. [`resolve_lang`] picks it when
//! there is no request, for example for the title of a push message. [`get_locale_message`]
//! looks a key up and fills its placeholders.
//!
//! Python reads the Flask request, the config file and the operating system inside these
//! functions. Here the callers pass what they read, so tests can inject it.

mod catalog;
mod plist;

use std::path::{Path, PathBuf};

use crate::pycompat;

pub use catalog::{lookup as catalog_lookup, table as catalog_table};

/// The languages that have a catalog.
pub const SUPPORTED_LANGS: [&str; 3] = ["en", "zh-CN", "zh-TW"];
/// The language of everything that is not Chinese, and of a request that names none.
pub const DEFAULT_LANG: &str = "en";

/// Environment variables that name the language of a POSIX system, in order of priority.
const POSIX_LANG_VARS: [&str; 4] = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"];

/// A language tag as one of [`SUPPORTED_LANGS`]. Anything that is not Chinese becomes English.
///
/// Traditional Chinese is `zh-TW`, `zh-HK`, `zh-MO`, `zh-Hant` and `zh-Hant-*`. Every other
/// `zh*` tag is `zh-CN`.
pub fn normalize_lang(raw: &str) -> &'static str {
    let lowered = pycompat::strip(raw).to_lowercase();
    if lowered.starts_with("zh") {
        let traditional = matches!(lowered.as_str(), "zh-tw" | "zh-hk" | "zh-mo" | "zh-hant")
            || lowered.starts_with("zh-hant-");
        return if traditional { "zh-TW" } else { "zh-CN" };
    }
    // `en` and every other language end here.
    DEFAULT_LANG
}

/// A tag such as `zh_CN.UTF-8`, `zh-Hant-TW` or `en` as a language the page speaks.
///
/// Other languages, and no language at all (empty, `C`, `POSIX`, `C.UTF-8`), give `None`. They
/// do not turn into English as [`normalize_lang`] would do it: the caller needs the `None` to
/// move on to the next candidate.
pub fn supported_lang(tag: &str) -> Option<&'static str> {
    let stripped = pycompat::strip(tag);
    let name = stripped.split('.').next().unwrap_or_default();
    let name = name.split('@').next().unwrap_or_default();
    let name = name.replace('_', "-");
    let head: String = name.chars().take(2).collect::<String>().to_lowercase();
    if head != "zh" && head != "en" {
        return None;
    }
    Some(normalize_lang(&name))
}

/// The language of an `Accept-Language` value that has the highest q value and that the page
/// speaks. Of equal q values the first one wins. `q=0` means "not wanted". `None` when no entry
/// qualifies.
///
/// The q value is read as Python's `float()` reads it. A q value that does not parse counts as
/// 0. Only the first parameter of an entry can be `q`.
pub fn preferred_request_lang(accept: &str) -> Option<&'static str> {
    let mut best = None;
    let mut best_q = 0.0_f64;
    for entry in accept.split(',') {
        let (tag, params) = entry.split_once(';').unwrap_or((entry, ""));
        let Some(lang) = supported_lang(tag) else {
            continue;
        };
        let (name, value) = params.split_once('=').unwrap_or((params, ""));
        let q = if pycompat::strip(name).to_lowercase() == "q" {
            pycompat::float_from_str(value).unwrap_or(0.0)
        } else {
            1.0
        };
        if q > best_q {
            best = Some(lang);
            best_q = q;
        }
    }
    best
}

/// The language of a request: its `Accept-Language` header if that names a language the page
/// speaks, else the `web_ui.language` setting unless it is `auto`, else English.
///
/// `accept_language` is the header value, `None` when the request has none or there is no
/// request. The system language plays no part here.
pub fn detect_request_lang(accept_language: Option<&str>, configured: &str) -> &'static str {
    if let Some(accept) = accept_language.filter(|a| !a.is_empty())
        && let Some(lang) = preferred_request_lang(accept)
    {
        return lang;
    }
    if configured != "auto" {
        return normalize_lang(configured);
    }
    DEFAULT_LANG
}

/// The display languages of the macOS user, most wanted first: the `AppleLanguages` array of
/// `~/Library/Preferences/.GlobalPreferences.plist`.
///
/// A file that is missing, unreadable, not a property list or of another shape gives an empty
/// list.
pub fn macos_languages(home: &Path) -> Vec<String> {
    let path = home
        .join("Library")
        .join("Preferences")
        .join(".GlobalPreferences.plist");
    match std::fs::read(path) {
        Ok(bytes) => plist::apple_languages(&bytes),
        Err(_) => Vec::new(),
    }
}

/// A Windows LANGID as a language the page speaks, `None` for any other language.
pub fn lang_from_windows_langid(langid: i64) -> Option<&'static str> {
    match langid & 0x3FF {
        0x09 => Some("en"),
        // Traditional: Taiwan 0x0404, Hong Kong 0x0C04, Macau 0x1404 and neutral zh-Hant 0x7C04
        // (sublanguages 1, 3, 5 and 0x1F). Mainland 0x0804, Singapore 0x1004 and neutral 0x0004
        // are simplified.
        0x04 => Some(if matches!(langid >> 10, 0x01 | 0x03 | 0x05 | 0x1F) {
            "zh-TW"
        } else {
            "zh-CN"
        }),
        _ => None,
    }
}

/// The Windows display language (`GetUserDefaultUILanguage`).
///
/// Always `None`. Reading it takes a call into the Windows API, which needs `unsafe` code, and
/// this crate forbids that. Python also returns `None` when the call fails. The detection then
/// falls through to the environment variables, which is the same path.
fn windows_ui_langid() -> Option<i64> {
    None
}

/// The display language of the operating system, one of [`SUPPORTED_LANGS`], or `None`.
///
/// `platform` is Python's `sys.platform`: `darwin` reads the `AppleLanguages` of the user at
/// `home`, `win32` asks Windows. After that the variables `LANGUAGE` (a colon-separated list),
/// `LC_ALL`, `LC_MESSAGES` and `LANG` are read, in this order. The first tag that the page
/// speaks wins. `C` and `POSIX` mean no language. `var` reads one environment variable.
pub fn detect_system_lang_with(
    platform: &str,
    var: &dyn Fn(&str) -> Option<String>,
    home: Option<&Path>,
) -> Option<&'static str> {
    let mut tags: Vec<String> = Vec::new();
    match platform {
        "darwin" => {
            if let Some(home) = home {
                tags.extend(macos_languages(home));
            }
        }
        "win32" => {
            if let Some(lang) = windows_ui_langid().and_then(lang_from_windows_langid) {
                return Some(lang);
            }
        }
        _ => {}
    }
    for name in POSIX_LANG_VARS {
        let value = var(name).unwrap_or_default();
        tags.extend(value.split(':').map(str::to_owned));
    }
    tags.iter().find_map(|tag| supported_lang(tag))
}

/// [`detect_system_lang_with`] for this process: its platform, its environment and its home.
pub fn detect_system_lang() -> Option<&'static str> {
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let var = |name: &str| std::env::var_os(name).map(|value| value.to_string_lossy().into_owned());
    let home = std::env::var_os("HOME").map(PathBuf::from);
    detect_system_lang_with(platform, &var, home.as_deref())
}

/// The language to use when no request can be asked: the setting if it names one, else the
/// system language, else English. `configured` is `web_ui.language`.
pub fn resolve_lang(configured: Option<&str>) -> &'static str {
    resolve_lang_with(configured, detect_system_lang)
}

/// [`resolve_lang`] with the system language given by `system`, which runs only when needed.
pub fn resolve_lang_with(
    configured: Option<&str>,
    system: impl FnOnce() -> Option<&'static str>,
) -> &'static str {
    let raw = pycompat::strip(configured.unwrap_or_default());
    if !raw.is_empty() && raw.to_lowercase() != "auto" {
        return normalize_lang(raw);
    }
    system().unwrap_or(DEFAULT_LANG)
}

/// The text for `key` in `lang`, with `{name}` placeholders filled from `kwargs`.
///
/// An unknown language, or a key that language lacks, falls back to English. A key that English
/// lacks too is returned as it is. Placeholders are only filled when `kwargs` is not empty. If
/// the text names a placeholder that `kwargs` lacks, the text comes back unfilled.
pub fn get_locale_message(key: &str, lang: &str, kwargs: &[(&str, &str)]) -> String {
    let text = catalog::lookup(lang, key)
        .or_else(|| catalog::lookup(DEFAULT_LANG, key))
        .unwrap_or(key);
    if kwargs.is_empty() {
        return text.to_owned();
    }
    fill(text, kwargs).unwrap_or_else(|| text.to_owned())
}

/// `str.format(**kwargs)` for the texts of the catalog: `{name}` placeholders, `{{` and `}}`.
///
/// `None` stands for the `KeyError` and `IndexError` that Python catches, so the caller keeps
/// the text as it is. A text with a placeholder form that no catalog entry uses (a number, a
/// conversion, a format spec, an attribute or index) also gives `None`.
fn fill(text: &str, kwargs: &[(&str, &str)]) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                let mut name = String::new();
                loop {
                    match chars.next()? {
                        '}' => break,
                        other => name.push(other),
                    }
                }
                let valid = !name.is_empty()
                    && !name.chars().next().is_some_and(|c| c.is_ascii_digit())
                    && name.chars().all(|c| c == '_' || c.is_alphanumeric());
                if !valid {
                    return None;
                }
                let (_, value) = kwargs.iter().find(|(k, _)| *k == name)?;
                out.push_str(value);
            }
            '}' => return None,
            other => out.push(other),
        }
    }
    Some(out)
}
