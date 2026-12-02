//! The few server messages that the request layer says: why a body was refused, and which limit
//! a request passed.
//!
//! Port of the part of `i18n.py` that `_request_body.py` uses: `normalize_lang`,
//! `_preferred_request_lang`, `detect_request_lang` and `get_locale_message` for five keys. The
//! i18n slice owns the full catalog and will replace this module. The texts here are copies.

use crate::pycompat;

pub const DEFAULT_LANG: &str = "en";

/// `(key, en, zh-CN, zh-TW)`. A placeholder is written `{name}`.
const CATALOG: [(&str, &str, &str, &str); 5] = [
    (
        "feedback.bodyMustBeJson",
        "Request body must be valid JSON, sent with Content-Type: application/json",
        "请求体必须是合法的 JSON，并带上 Content-Type: application/json",
        "請求主體必須是有效的 JSON，並帶上 Content-Type: application/json",
    ),
    (
        "feedback.bodyMustBeObject",
        "Request body must be a JSON object, not an array or a single value",
        "请求体必须是 JSON 对象，不能是数组或单个值",
        "請求主體必須是 JSON 物件，不能是陣列或單一值",
    ),
    (
        "feedback.payloadTooLarge",
        "Request is larger than the server accepts (limit: {limit})",
        "请求体超过服务器允许的上限（{limit}）",
        "請求主體超過伺服器允許的上限（{limit}）",
    ),
    (
        "feedback.requestLimitsExceeded",
        "Request exceeds a server limit (total {limit}, {field_limit} per text field, {parts} form parts)",
        "请求超出服务器限制（总计 {limit}，每个文本字段 {field_limit}，最多 {parts} 个表单字段）",
        "請求超出伺服器限制（總計 {limit}，每個文字欄位 {field_limit}，最多 {parts} 個表單欄位）",
    ),
    (
        "notify.invalidFieldValue",
        "Invalid value for: {fields}",
        "以下字段的值无效：{fields}",
        "以下欄位的值無效：{fields}",
    ),
];

/// A language tag as one of `en`, `zh-CN`, `zh-TW`. Anything else is English.
pub fn normalize_lang(raw: &str) -> &'static str {
    let lowered = pycompat::strip(raw).to_lowercase();
    if lowered.starts_with("zh") {
        if matches!(lowered.as_str(), "zh-tw" | "zh-hk" | "zh-mo" | "zh-hant")
            || lowered.starts_with("zh-hant-")
        {
            return "zh-TW";
        }
        return "zh-CN";
    }
    DEFAULT_LANG
}

/// `zh_CN.UTF-8`, `zh-Hant-TW`, `en` and the like as a language of the page. Other languages are
/// `None`, so the caller can try the next candidate.
fn supported_lang(tag: &str) -> Option<&'static str> {
    let before_dot = pycompat::strip(tag).split('.').next().unwrap_or("");
    let before_at = before_dot.split('@').next().unwrap_or("");
    let name = before_at.replace('_', "-");
    let prefix: String = name.chars().take(2).collect::<String>().to_lowercase();
    if prefix != "zh" && prefix != "en" {
        return None;
    }
    Some(normalize_lang(&name))
}

/// The language with the highest `q` in an `Accept-Language` header. Of equal values the first
/// wins, and `q=0` means "not wanted".
pub fn preferred_request_lang(accept: &str) -> Option<&'static str> {
    let mut best: Option<&'static str> = None;
    let mut best_q = 0.0_f64;
    for entry in accept.split(',') {
        let (tag, params) = entry.split_once(';').unwrap_or((entry, ""));
        let Some(lang) = supported_lang(tag) else {
            continue;
        };
        let mut q = 1.0;
        let (name, value) = params.split_once('=').unwrap_or((params, ""));
        if pycompat::strip(name).to_lowercase() == "q" {
            q = pycompat::float_from_str(value).unwrap_or(0.0);
        }
        if q > best_q {
            best = Some(lang);
            best_q = q;
        }
    }
    best
}

/// The language of the answer: the `Accept-Language` header, else `web_ui.language` unless it is
/// `auto`, else English.
pub fn detect_request_lang(accept_language: Option<&str>, configured: &str) -> &'static str {
    if let Some(accept) = accept_language.filter(|text| !text.is_empty())
        && let Some(lang) = preferred_request_lang(accept)
    {
        return lang;
    }
    if configured != "auto" {
        return normalize_lang(configured);
    }
    DEFAULT_LANG
}

/// The text for `key` in `lang`, with `{name}` placeholders filled from `args`. A language that
/// the catalog lacks gives English, and a key that it lacks gives the key.
pub fn message(key: &str, lang: &str, args: &[(&str, &str)]) -> String {
    let Some(row) = CATALOG.iter().find(|row| row.0 == key) else {
        return key.to_owned();
    };
    let text = match lang {
        "zh-CN" => row.2,
        "zh-TW" => row.3,
        _ => row.1,
    };
    // `str.format` fails as a whole when one placeholder has no value. The text stays as it is.
    if args.is_empty() || !placeholders(text).all(|name| args.iter().any(|(n, _)| *n == name)) {
        return text.to_owned();
    }
    // One pass, so that a value which looks like a placeholder is not filled a second time.
    let mut filled = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        filled.push_str(&rest[..open]);
        let tail = &rest[open + 1..];
        let Some(close) = tail.find('}') else {
            rest = &rest[open..];
            break;
        };
        match args.iter().find(|(name, _)| *name == &tail[..close]) {
            Some((_, value)) => filled.push_str(value),
            None => filled.push_str(&rest[open..open + close + 2]),
        }
        rest = &tail[close + 1..];
    }
    filled.push_str(rest);
    filled
}

/// The names inside `{...}` in `text`.
fn placeholders(text: &str) -> impl Iterator<Item = &str> {
    text.split('{')
        .skip(1)
        .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_fold_like_the_page_does() {
        assert_eq!(normalize_lang("zh-Hant-TW"), "zh-TW");
        assert_eq!(normalize_lang(" ZH-hk "), "zh-TW");
        assert_eq!(normalize_lang("zh"), "zh-CN");
        assert_eq!(normalize_lang("fr"), "en");
    }

    #[test]
    fn the_accept_language_header_wins_over_the_setting() {
        assert_eq!(detect_request_lang(Some("zh-CN,en;q=0.5"), "en"), "zh-CN");
        assert_eq!(detect_request_lang(Some("fr"), "zh-TW"), "zh-TW");
        assert_eq!(detect_request_lang(None, "auto"), "en");
        assert_eq!(detect_request_lang(Some("de, en;q=0.1"), "auto"), "en");
    }

    #[test]
    fn placeholders_are_filled() {
        assert_eq!(
            message("feedback.payloadTooLarge", "en", &[("limit", "101 MB")]),
            "Request is larger than the server accepts (limit: 101 MB)"
        );
        assert_eq!(message("nope", "en", &[]), "nope");
    }
}
