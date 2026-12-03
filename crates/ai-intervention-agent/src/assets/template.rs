//! The two pages that the server renders: `web_ui.html` for `/` and `offline.html`.
//!
//! Flask renders them with Jinja2. The output has to match byte for byte, so the engine is set up
//! the way Flask sets up Jinja:
//!
//! * Auto escaping uses markupsafe's entities: `&amp;`, `&lt;`, `&gt;`, `&#39;` and `&#34;`.
//! * `tojson` is Flask's. It writes `json.dumps` text with sorted keys and only ASCII, and it
//!   turns `<`, `>`, `&` and `'` into `\u003c`, `\u003e`, `\u0026` and `\u0027`. The result is safe.
//! * `str.replace` works on a string, as the page uses it on the inline locale text.
//!
//! The context is what `WebFeedbackUI._get_template_context` builds. Every static file in the
//! page URL carries `?v=` and the last eight digits of its modification time.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::OnceLock;

use minijinja::value::{Value, ValueKind};
use minijinja::{AutoEscape, Environment, Error, ErrorKind, escape_formatter};

use super::embedded::Root;
use super::routing::escape_html;
use crate::pycompat;
use crate::web::body::MAX_TEXT_FIELD_BYTES;

/// `GITHUB_URL` of `web_ui.py`.
pub const GITHUB_URL: &str = "https://github.com/XIADENGMA/ai-intervention-agent";

/// `_RTL_LANG_PREFIXES`: the primary language subtags written right to left.
const RTL_LANG_PREFIXES: [&str; 12] = [
    "ar", "fa", "he", "iw", "ps", "ur", "yi", "ug", "ckb", "ku", "dv", "sd",
];

/// The languages whose catalog the page carries inline.
const INLINE_LANGUAGES: [&str; 3] = ["en", "zh-CN", "zh-TW"];

/// The template variable of every static file and the file it names.
const FILE_VERSIONS: [(&str, Root, &str); 31] = [
    ("css_version", Root::Static, "css/main.css"),
    ("multi_task_version", Root::Static, "js/multi_task.js"),
    ("theme_version", Root::Static, "js/theme.js"),
    ("app_version", Root::Static, "js/app.js"),
    ("prism_css_version", Root::Static, "css/prism.css"),
    (
        "tri_state_panel_css_version",
        Root::Static,
        "css/tri-state-panel.css",
    ),
    (
        "mathjax_loader_version",
        Root::Static,
        "js/mathjax-loader.js",
    ),
    (
        "validation_utils_version",
        Root::Static,
        "js/validation-utils.js",
    ),
    (
        "keyboard_shortcuts_version",
        Root::Static,
        "js/keyboard-shortcuts.js",
    ),
    ("dom_security_version", Root::Static, "js/dom-security.js"),
    (
        "notification_manager_version",
        Root::Static,
        "js/notification-manager.js",
    ),
    (
        "settings_manager_version",
        Root::Static,
        "js/settings-manager.js",
    ),
    ("image_upload_version", Root::Static, "js/image-upload.js"),
    (
        "tri_state_panel_version",
        Root::Static,
        "js/tri-state-panel.js",
    ),
    (
        "tri_state_panel_loader_version",
        Root::Static,
        "js/tri-state-panel-loader.js",
    ),
    (
        "tri_state_panel_bootstrap_version",
        Root::Static,
        "js/tri-state-panel-bootstrap.js",
    ),
    ("lottie_min_version", Root::Static, "js/lottie.min.js"),
    ("i18n_js_version", Root::Static, "js/i18n.js"),
    ("state_js_version", Root::Static, "js/state.js"),
    ("marked_js_version", Root::Static, "js/marked.js"),
    ("prism_min_js_version", Root::Static, "js/prism.min.js"),
    (
        "code_highlight_version",
        Root::Static,
        "js/code-highlight.js",
    ),
    (
        "feedback_textarea_height_version",
        Root::Static,
        "js/feedback_textarea_height.js",
    ),
    (
        "feedback_options_dock_version",
        Root::Static,
        "js/feedback_options_dock.js",
    ),
    (
        "feedback_char_counter_version",
        Root::Static,
        "js/feedback_char_counter.js",
    ),
    (
        "feedback_drafts_version",
        Root::Static,
        "js/feedback_drafts.js",
    ),
    ("ios_a2hs_hint_version", Root::Static, "js/ios_a2hs_hint.js"),
    (
        "feedback_submit_mode_version",
        Root::Static,
        "js/feedback_submit_mode.js",
    ),
    (
        "keyboard_shortcut_help_version",
        Root::Static,
        "js/keyboard_shortcut_help.js",
    ),
    (
        "slash_commands_version",
        Root::Static,
        "js/slash-commands.js",
    ),
    // `/icons/*` is cached for a week, so a regenerated icon needs its own URL.
    (
        "apple_touch_icon_version",
        Root::Icons,
        "apple-touch-icon.png",
    ),
];

/// The locale files named in `locale_versions`, by key.
const LOCALE_VERSIONS: [(&str, &str); 4] = [
    ("en", "locales/en.json"),
    ("zh-CN", "locales/zh-CN.json"),
    ("zh-TW", "locales/zh-TW.json"),
    ("pseudo", "locales/_pseudo/pseudo.json"),
];

/// What the main page needs from the request and the settings.
#[derive(Debug, Clone, Copy)]
pub struct Index<'a> {
    /// The CSP nonce of this request.
    pub nonce: &'a str,
    /// `web_ui.language` as the settings hold it: `auto`, `en`, `zh-CN` or `zh-TW`.
    pub language: &'a str,
    /// `web_ui.ios_a2hs_hint_dismissed`.
    pub ios_a2hs_dismissed: bool,
    /// The version of the page build when the server serves the WebAssembly page: it makes
    /// `wasm_ui` true in the template and is the `?v=` of the loader. `None` is the page of the
    /// Python server, with its project scripts.
    pub wasm_version: Option<&'a str>,
}

/// `_compute_file_version`: the last eight digits of the whole seconds of the modification time,
/// or `1` when the file is missing.
pub fn file_version(root: Root, path: &str) -> String {
    match root.get(path) {
        Some(file) => {
            let digits = file.modified.to_string();
            digits[digits.len().saturating_sub(8)..].to_owned()
        }
        None => "1".to_owned(),
    }
}

/// `_read_inline_locale_json`: the compact JSON text of a locale file, or `None` when the language
/// has no inline catalog or the file is not a JSON object.
pub fn inline_locale_json(language: &str) -> Option<&'static str> {
    static CACHE: OnceLock<BTreeMap<&'static str, Option<String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        INLINE_LANGUAGES
            .iter()
            .map(|&language| {
                let text = Root::Static
                    .get(&format!("locales/{language}.json"))
                    .and_then(|file| serde_json::from_slice::<serde_json::Value>(&file.data).ok())
                    .filter(serde_json::Value::is_object)
                    .and_then(|value| serde_json::to_string(&value).ok());
                (language, text)
            })
            .collect()
    });
    cache.get(language)?.as_deref()
}

/// `html_lang` and `html_dir` for a language setting.
fn html_language(language: &str) -> (&str, &'static str) {
    let html_lang = if INLINE_LANGUAGES.contains(&language) {
        language
    } else {
        "en"
    };
    let lowered = html_lang.to_lowercase();
    let primary = lowered.split('-').next().unwrap_or("");
    let dir = if RTL_LANG_PREFIXES.contains(&primary) {
        "rtl"
    } else {
        "ltr"
    };
    (html_lang, dir)
}

/// How the context asks for the version of a file: the directory and the path inside it.
pub type Versions<'a> = &'a dyn Fn(Root, &str) -> String;

/// The variables of `web_ui.html`, as `_get_template_context` returns them.
fn index_context(index: &Index<'_>, versions: Versions<'_>) -> Value {
    let (html_lang, html_dir) = html_language(index.language);
    let mut pairs: Vec<(&str, Value)> = vec![
        ("csp_nonce", Value::from(index.nonce)),
        ("version", Value::from(env!("CARGO_PKG_VERSION"))),
        ("github_url", Value::from(GITHUB_URL)),
        ("language", Value::from(index.language)),
        ("html_lang", Value::from(html_lang)),
        ("html_dir", Value::from(html_dir)),
        ("ios_a2hs_dismissed", Value::from(index.ios_a2hs_dismissed)),
        ("wasm_ui", Value::from(index.wasm_version.is_some())),
        (
            "wasm_version",
            Value::from(index.wasm_version.unwrap_or_default()),
        ),
        (
            "feedback_text_max_bytes",
            Value::from(MAX_TEXT_FIELD_BYTES.to_string()),
        ),
        (
            "inline_locale_json",
            Value::from(inline_locale_json(index.language).map(str::to_owned)),
        ),
    ];
    for (name, root, path) in FILE_VERSIONS {
        pairs.push((name, Value::from(versions(root, path))));
    }
    let locales = Value::from_pairs(
        LOCALE_VERSIONS
            .iter()
            .map(|(key, path)| (*key, Value::from(versions(Root::Static, path)))),
    );
    pairs.push(("locale_versions", locales));
    Value::from_pairs(pairs)
}

/// Python's `str(value)` for what the pages print.
fn python_text(value: &Value) -> String {
    match value.kind() {
        ValueKind::Undefined => String::new(),
        ValueKind::None => "None".to_owned(),
        ValueKind::Bool => if value.is_true() { "True" } else { "False" }.to_owned(),
        _ => value.to_string(),
    }
}

/// Write `json.dumps(value, sort_keys=True)` with `ensure_ascii`, as Flask's provider does.
fn dump_json(value: &Value, out: &mut String) -> Result<(), Error> {
    match value.kind() {
        ValueKind::Undefined | ValueKind::None => out.push_str("null"),
        ValueKind::Bool => out.push_str(if value.is_true() { "true" } else { "false" }),
        ValueKind::Number => {
            if value.is_integer() {
                match value.as_i64() {
                    Some(number) => {
                        let _ = write!(out, "{number}");
                    }
                    None => out.push_str(&value.to_string()),
                }
            } else {
                let number = f64::try_from(value.clone())?;
                if number.is_nan() {
                    out.push_str("NaN");
                } else if number.is_infinite() {
                    out.push_str(if number > 0.0 {
                        "Infinity"
                    } else {
                        "-Infinity"
                    });
                } else {
                    out.push_str(&pycompat::float_repr(number));
                }
            }
        }
        ValueKind::String => dump_json_string(value.as_str().unwrap_or(""), out),
        ValueKind::Seq | ValueKind::Iterable => {
            out.push('[');
            for (index, item) in value.try_iter()?.enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                dump_json(&item, out)?;
            }
            out.push(']');
        }
        ValueKind::Map => {
            let mut entries: Vec<(String, Value)> = Vec::new();
            for key in value.try_iter()? {
                let item = value.get_item(&key)?;
                entries.push((python_text(&key), item));
            }
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            out.push('{');
            for (index, (key, item)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                dump_json_string(key, out);
                out.push_str(": ");
                dump_json(item, out)?;
            }
            out.push('}');
        }
        _ => {
            return Err(Error::new(
                ErrorKind::InvalidOperation,
                "value is not JSON serializable",
            ));
        }
    }
    Ok(())
}

/// A JSON string with only ASCII: `\uXXXX` in lower case for the rest, surrogate pairs above the
/// basic plane.
fn dump_json_string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }
    out.push('"');
}

/// Flask's `tojson` filter: `htmlsafe_json_dumps`.
fn tojson(value: Value) -> Result<Value, Error> {
    let mut text = String::new();
    dump_json(&value, &mut text)?;
    let text = text
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\'', "\\u0027");
    Ok(Value::from_safe_string(text))
}

/// `str.replace(old, new[, count])`, the only string method the pages call.
fn str_replace(text: &str, args: &[Value]) -> Result<Value, Error> {
    let bad = || {
        Error::new(
            ErrorKind::InvalidOperation,
            "replace takes two or three arguments",
        )
    };
    let (old, new, count) = match args {
        [old, new] => (old, new, None),
        [old, new, count] => (old, new, count.as_i64()),
        _ => return Err(bad()),
    };
    let (Some(old), Some(new)) = (old.as_str(), new.as_str()) else {
        return Err(bad());
    };
    let replaced = match count {
        Some(limit) if limit >= 0 => text.replacen(old, new, usize::try_from(limit).unwrap_or(0)),
        _ => text.replace(old, new),
    };
    Ok(Value::from(replaced))
}

/// An engine that behaves like Flask's Jinja environment, without templates.
fn flask_environment() -> Environment<'static> {
    let mut env = Environment::new();
    env.set_formatter(|out, state, value| {
        if matches!(state.auto_escape(), AutoEscape::Html) && !value.is_safe() {
            out.write_str(&escape_html(&python_text(value)))
                .map_err(Error::from)
        } else {
            escape_formatter(out, state, value)
        }
    });
    env.set_unknown_method_callback(
        |_state, value, method, args| match (value.as_str(), method) {
            (Some(text), "replace") => str_replace(text, args),
            _ => Err(Error::from(ErrorKind::UnknownMethod)),
        },
    );
    env.add_filter("tojson", tojson);
    env
}

/// The engine with the two page templates. Built once.
fn environment() -> &'static Environment<'static> {
    static ENVIRONMENT: OnceLock<Environment<'static>> = OnceLock::new();
    ENVIRONMENT.get_or_init(|| {
        let mut env = flask_environment();
        for name in ["web_ui.html", "offline.html"] {
            let source = Root::Templates
                .get(name)
                .and_then(|file| file.text().map(str::to_owned))
                .unwrap_or_else(|| panic!("the template {name} is embedded and is UTF-8"));
            env.add_template_owned(name, source)
                .unwrap_or_else(|error| panic!("the template {name} compiles: {error}"));
        }
        env
    })
}

/// `render_template("web_ui.html", **self._get_template_context())`.
pub fn render_index(index: &Index<'_>) -> Result<String, Error> {
    render_index_with(index, &file_version)
}

/// Like `render_index`, with the file versions chosen by the caller. A test pins them, so that
/// the page does not depend on the modification times of the files.
pub fn render_index_with(index: &Index<'_>, versions: Versions<'_>) -> Result<String, Error> {
    environment()
        .get_template("web_ui.html")?
        .render(index_context(index, versions))
}

/// `render_template("offline.html")`. The only variable is the nonce, which a context processor
/// adds to every template.
pub fn render_offline(nonce: &str) -> Result<String, Error> {
    environment()
        .get_template("offline.html")?
        .render(Value::from_pairs([("csp_nonce", Value::from(nonce))]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(language: &str, dismissed: bool) -> String {
        render_index(&Index {
            nonce: "NONCE",
            language,
            ios_a2hs_dismissed: dismissed,
            wasm_version: None,
        })
        .expect("render")
    }

    /// Render `source` as a template named `*.html`, so that auto escaping is on.
    fn render_html(source: &str, pairs: Vec<(&str, Value)>) -> String {
        let mut env = flask_environment();
        env.add_template_owned("probe.html", source.to_owned())
            .expect("compile");
        env.get_template("probe.html")
            .expect("template")
            .render(Value::from_pairs(pairs))
            .expect("render")
    }

    #[test]
    fn both_templates_compile_and_render() {
        let page = index("auto", false);
        assert!(page.starts_with("<!doctype html>\n<html lang=\"en\" dir=\"ltr\">"));
        assert!(page.contains("nonce=\"NONCE\""));
        assert!(!page.contains("{{"), "no placeholder is left");
        let offline = render_offline("NONCE").expect("render");
        assert!(offline.contains("nonce=\"NONCE\""));
        assert!(!offline.contains("{{"));
    }

    #[test]
    fn file_versions_are_eight_digits_or_one() {
        let version = file_version(Root::Static, "css/main.css");
        assert_eq!(version.len(), 8);
        assert!(version.chars().all(|c| c.is_ascii_digit()));
        assert_eq!(file_version(Root::Static, "css/missing.css"), "1");
        for (name, root, path) in FILE_VERSIONS {
            assert!(
                root.is_file(path),
                "{name} names {path}, which is not embedded"
            );
        }
        for (key, path) in LOCALE_VERSIONS {
            assert!(Root::Static.is_file(path), "{key} names {path}");
        }
    }

    #[test]
    fn every_variable_of_the_template_is_in_the_context() {
        let source = Root::Templates.get("web_ui.html").expect("template");
        let source = source.text().expect("utf-8");
        let context = index_context(
            &Index {
                nonce: "N",
                language: "en",
                ios_a2hs_dismissed: false,
                wasm_version: None,
            },
            &file_version,
        );
        let mut rest = source;
        while let Some(start) = rest.find("{{") {
            let tail = &rest[start + 2..];
            let end = tail.find("}}").expect("closed");
            let expression = tail[..end].trim();
            let name: String = expression
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let value = context.get_attr(&name).expect("attribute");
            assert!(!value.is_undefined(), "{name} is not in the context");
            rest = &tail[end + 2..];
        }
    }

    #[test]
    fn autoescape_uses_the_markupsafe_entities() {
        let text = || vec![("text", Value::from("<a href='x'>&\"</a>"))];
        assert_eq!(
            render_html("{{ text }}", text()),
            "&lt;a href=&#39;x&#39;&gt;&amp;&#34;&lt;/a&gt;"
        );
        assert_eq!(
            render_html("{{ text|safe }}", vec![("text", Value::from("<b>"))]),
            "<b>"
        );
        assert_eq!(
            render_html(
                "{{ flag }}{{ nothing }}",
                vec![("flag", Value::from(true)), ("nothing", Value::from(())),]
            ),
            "TrueNone"
        );
    }

    #[test]
    fn tojson_matches_flask() {
        let render = |value: Value| render_html("{{ value|tojson }}", vec![("value", value)]);
        assert_eq!(render(Value::from("zh-CN")), "\"zh-CN\"");
        assert_eq!(render(Value::from(true)), "true");
        assert_eq!(render(Value::from(false)), "false");
        assert_eq!(
            render(Value::from("<&>'\"\\\n")),
            "\"\\u003c\\u0026\\u003e\\u0027\\\"\\\\\\n\""
        );
        assert_eq!(
            render(Value::from("噔😀é")),
            "\"\\u5654\\ud83d\\ude00\\u00e9\""
        );
        let map = Value::from_pairs([("zh-TW", "2"), ("en", "1"), ("pseudo", "3")]);
        assert_eq!(
            render(map),
            "{\"en\": \"1\", \"pseudo\": \"3\", \"zh-TW\": \"2\"}"
        );
        assert_eq!(render(Value::from(7)), "7");
        assert_eq!(render(Value::from(())), "null");
    }

    #[test]
    fn replace_works_on_strings() {
        let rendered = render_html(
            "{{ text.replace('<', '\\\\u003c')|safe }}",
            vec![("text", Value::from("{\"a\":\"</script>\"}"))],
        );
        assert_eq!(rendered, "{\"a\":\"\\u003c/script>\"}");
    }

    #[test]
    fn language_decides_the_inline_catalog_and_the_html_attributes() {
        let en = index("en", false);
        assert!(en.starts_with("<!doctype html>\n<html lang=\"en\" dir=\"ltr\">"));
        assert!(en.contains("window._AIIA_INLINE_LOCALE_LANG = \"en\";"));
        let cn = index("zh-CN", false);
        assert!(cn.contains("<html lang=\"zh-CN\" dir=\"ltr\">"));
        assert!(cn.contains("window._AIIA_INLINE_LOCALE_LANG = \"zh-CN\";"));
        let auto = index("auto", false);
        assert!(auto.contains("<html lang=\"en\" dir=\"ltr\">"));
        assert!(!auto.contains("window._AIIA_INLINE_LOCALE_LANG = "));
        assert!(auto.contains("window.AIIA_CONFIG_LANG = \"auto\";"));
        let odd = index("zh-cn", false);
        assert!(odd.contains("<html lang=\"en\" dir=\"ltr\">"));
        assert!(!odd.contains("window._AIIA_INLINE_LOCALE_LANG = "));
        assert!(odd.contains("window.AIIA_CONFIG_LANG = \"zh-cn\";"));
    }

    /// The page for a context in which the two names of the switch are what the test says. `None`
    /// leaves a name out, which is what the template sees when a server that knows nothing of the
    /// switch renders it.
    fn page_with(wasm_ui: Option<bool>, wasm_version: Option<&str>) -> String {
        let context = index_context(
            &Index {
                nonce: "NONCE",
                language: "en",
                ios_a2hs_dismissed: false,
                wasm_version: None,
            },
            &file_version,
        );
        let mut pairs: Vec<(String, Value)> = context
            .try_iter()
            .expect("the context is a map")
            .filter(|key| !matches!(key.as_str(), Some("wasm_ui" | "wasm_version")))
            .map(|key| {
                let value = context.get_item(&key).expect("a value");
                (key.as_str().expect("a name").to_owned(), value)
            })
            .collect();
        if let Some(on) = wasm_ui {
            pairs.push(("wasm_ui".to_owned(), Value::from(on)));
        }
        if let Some(version) = wasm_version {
            pairs.push(("wasm_version".to_owned(), Value::from(version)));
        }
        environment()
            .get_template("web_ui.html")
            .expect("template")
            .render(Value::from_pairs(pairs))
            .expect("render")
    }

    fn page_on(version: &str) -> String {
        render_index(&Index {
            nonce: "NONCE",
            language: "en",
            ios_a2hs_dismissed: false,
            wasm_version: Some(version),
        })
        .expect("render")
    }

    /// What the page of the project scripts loads and the WebAssembly page does not.
    const REMOVED: [&str; 9] = [
        "/static/js/app.js",
        "/static/js/i18n.js",
        "/static/js/state.js",
        "/static/js/multi_task.js",
        "/static/js/settings-manager.js",
        "/static/js/slash-commands.js",
        "/static/js/tri-state-panel-loader.js",
        "/static/js/tri-state-panel-bootstrap.js",
        "@aiia/tri-state-panel",
    ];

    /// What both pages keep: the libraries and the inline globals that the page reads.
    const KEPT: [&str; 5] = [
        "/static/js/marked.js",
        "/static/js/prism.min.js",
        "/static/js/mathjax-loader.js",
        "window.AIIA_CONFIG_LANG",
        "window.AIIA_LOCALE_VERSIONS",
    ];

    #[test]
    fn a_switch_that_is_unset_or_false_leaves_the_page_of_the_project_scripts() {
        let unset = page_with(None, None);
        let off = page_with(Some(false), Some(""));
        assert_eq!(unset, off, "an undefined name is as false as a false one");
        assert_eq!(
            unset,
            index("en", false),
            "the context of the server has it off"
        );
        assert!(!unset.contains("/static/js/wasm/"));
        for script in REMOVED {
            assert!(unset.contains(script), "{script}");
        }
    }

    #[test]
    fn a_switch_that_is_on_has_one_loader_with_the_nonce_and_the_version() {
        let on = page_with(Some(true), Some("0123456789ab"));
        assert_eq!(on, page_on("0123456789ab"));
        let loader = "<script type=\"module\" src=\"/static/js/wasm/boot.js?v=0123456789ab\" \
                      nonce=\"NONCE\"></script>";
        assert_eq!(on.matches(loader).count(), 1);
        assert_eq!(on.matches("/static/js/wasm/").count(), 1);
        for script in REMOVED {
            assert!(!on.contains(script), "{script}");
        }
        for kept in KEPT {
            assert!(on.contains(kept), "{kept}");
        }
    }

    #[test]
    fn the_loader_takes_the_version_of_the_build_and_the_nonce_of_the_request() {
        assert!(page_on("ffffffffffff").contains("/static/js/wasm/boot.js?v=ffffffffffff\""));
        let page = render_index(&Index {
            nonce: "other-nonce",
            language: "zh-CN",
            ios_a2hs_dismissed: true,
            wasm_version: Some("0123456789ab"),
        })
        .expect("render");
        assert!(page.contains("boot.js?v=0123456789ab\" nonce=\"other-nonce\"></script>"));
        assert!(page.contains("window._AIIA_INLINE_LOCALE_LANG = \"zh-CN\";"));
        assert!(page.contains("window.AIIA_IOS_A2HS_DISMISSED = true;"));
    }

    #[test]
    fn the_dismissed_flag_reaches_the_page() {
        assert!(index("auto", true).contains("window.AIIA_IOS_A2HS_DISMISSED = true;"));
        assert!(index("auto", false).contains("window.AIIA_IOS_A2HS_DISMISSED = false;"));
    }

    #[test]
    fn no_language_that_the_page_accepts_is_written_right_to_left() {
        // Python has a table of right-to-left prefixes, but the page only ever takes `en`,
        // `zh-CN` and `zh-TW`. A language outside the three falls back to `en`.
        assert_eq!(html_language("en"), ("en", "ltr"));
        assert_eq!(html_language("zh-TW"), ("zh-TW", "ltr"));
        assert_eq!(html_language("ar"), ("en", "ltr"));
    }

    #[test]
    fn the_inline_catalog_is_compact_json_that_keeps_the_key_order() {
        let text = inline_locale_json("en").expect("en has an inline catalog");
        assert!(text.starts_with('{') && text.ends_with('}'));
        let value: serde_json::Value = serde_json::from_str(text).expect("json");
        assert!(value.is_object());
        assert_eq!(
            serde_json::to_string(&value).expect("dump"),
            text,
            "the text is compact"
        );
        let on_disk = Root::Static.get("locales/en.json").expect("en.json");
        let keys = |text: &str| -> Vec<String> {
            let value: serde_json::Value = serde_json::from_str(text).expect("json");
            value.as_object().expect("object").keys().cloned().collect()
        };
        assert_eq!(
            keys(text),
            keys(on_disk.text().expect("utf-8")),
            "the key order is the file order"
        );
        assert!(inline_locale_json("auto").is_none());
        assert!(inline_locale_json("zh-cn").is_none());
    }
}
