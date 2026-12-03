//! The translation lookup of the page: the port of the pure parts of `i18n.js`.
//!
//! [`Translator`] holds what the old file kept in its closure: the locale texts, the language on
//! screen, the counters of missing keys, and which locale files are on their way. The browser's
//! `Intl` comes in through the traits of [`crate::intl`].
//!
//! What the old file did to the world is left to the web layer, and this crate tells it what to
//! do. The web layer starts a fetch for every request that [`Translator::take_requests`] gives
//! and answers with [`Translator::finish_load`]. It writes the language, the direction and the
//! saved language that [`Translator::set_lang`] gives. It prints the lines of
//! [`Translator::take_diagnostics`] to the console. It walks the page with [`DOM_BINDINGS`].

mod format;
mod icu;
mod lang;

use std::collections::BTreeMap;

use serde_json::Value;

use crate::intl::{NumberFormat, PluralRules};
use crate::jscompat;

pub use format::{
    FSI, PDI, list_text, relative_from_now, relative_time_number, relative_time_text, wrap_bidi,
};
pub use icu::{
    Block, Kind, Options, Params, escape_apostrophes, find_block, interpolate_mustache,
    parse_options, render_blocks, render_message, replace_hash_at_depth0, select_plural_option,
    select_select_option, unescape_pua,
};
pub use lang::{
    DEFAULT_LANG, LangSources, PAGE_LANG_KEY, SAVED_LANG_KEY, detect_lang, lang_to_dir,
    normalize_lang,
};

/// What goes wrong in strict mode.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum I18nError {
    #[error("[i18n] missing key: {key} (lang={lang})")]
    MissingKey { key: String, lang: String },
    #[error("[i18n] non-string resolve: {key} (lang={lang}, type={node_type})")]
    NonString {
        key: String,
        lang: String,
        node_type: String,
    },
    /// The handler of missing keys failed, and strict mode lets the failure out. The text is what
    /// the handler gave.
    #[error("{0}")]
    Handler(String),
}

/// A line that the old code wrote to `console.warn`. The web layer prints it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Diagnostic {
    /// The handler of missing keys failed, and strict mode was off.
    HandlerFailed(String),
    /// A key led to something that is not text, once for each language and key.
    NonString {
        key: String,
        lang: String,
        node_type: String,
    },
}

impl Diagnostic {
    /// The arguments of the `console.warn` call, joined with spaces.
    pub fn console_text(&self) -> String {
        match self {
            Diagnostic::HandlerFailed(message) => {
                format!("[i18n] missing-key handler threw: {message}")
            }
            Diagnostic::NonString {
                key,
                lang,
                node_type,
            } => format!(
                "[i18n] resolved non-string: {key} (lang={lang}, type={node_type}, hint: try a deeper key)"
            ),
        }
    }
}

/// A key that led to something that is not text, as `_testingGetNonStringHits` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NonStringHit {
    pub lang: String,
    pub key: String,
    /// `typeof` of what was found, with `null` for null.
    pub node_type: String,
}

/// The handler of missing keys. It gets the key and the language, and it may fail with a text.
pub type MissingKeyHandler = Box<dyn FnMut(&str, &str) -> Result<(), String>>;

/// A locale file that the web layer has to fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocaleRequest {
    /// The language, normalized. Give it back to [`Translator::finish_load`].
    pub lang: String,
    pub url: String,
}

/// What [`Translator::begin_load`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Load {
    /// There is no address, so nothing is loaded.
    Skipped,
    /// A load of this language is on its way. The caller waits for that one.
    Joined,
    /// A request is queued for [`Translator::take_requests`].
    Started,
}

/// What [`Translator::ensure_default_locale`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnsureDefault {
    /// The default language is there.
    Ready,
    /// A load of the default language was asked for before. It is on its way, or it is over. A
    /// load that failed is not tried again.
    Asked,
    /// There is no base address.
    NoBase,
    /// The load starts now, or joins one that is on its way.
    Started,
}

/// How a load ended, as the web layer reports it.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// The request failed, the status was not ok, or the body was not JSON.
    Failed,
    /// The body, parsed.
    Json(Value),
}

/// What [`Translator::finish_load`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadDone {
    /// The old `loadLocale` promise: `true` for any answer that parsed, even one that registers
    /// nothing.
    pub ok: bool,
    /// The default language arrived because `t` or `init` asked for it, so the page is
    /// translated again.
    pub translate_dom: bool,
}

/// What [`Translator::set_lang`] did, for the web layer to write down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LangApplied {
    /// For `document.documentElement.lang` and for [`PAGE_LANG_KEY`] in `localStorage`.
    pub lang: &'static str,
    /// For `document.documentElement.dir`.
    pub dir: &'static str,
}

/// The options of `init`.
#[derive(Debug, Clone, Default)]
pub struct InitOptions {
    /// Locale texts that come with the page, by language, in the order to register them.
    pub locales: Vec<(String, Value)>,
    /// The language to use. Empty or `None` means detect it.
    pub lang: Option<String>,
    /// Where the locale files are. Empty or `None` means there is no loading.
    pub locale_base_url: Option<String>,
    /// `options.translateDOM !== false`.
    pub translate_dom: bool,
}

/// What `init` decided before its first wait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitPlan {
    pub lang: &'static str,
    /// The old code waits for the load of `lang`, which is queued, before it goes on. The web
    /// layer calls [`Translator::init_finish`] when [`Translator::finish_load`] has run for it.
    pub waits_for_load: bool,
    with_base_url: bool,
    translate_dom: bool,
}

/// What `init` does last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InitDone {
    pub applied: LangApplied,
    /// Walk the page with [`DOM_BINDINGS`].
    pub translate_dom: bool,
}

/// How the web layer applies a translation to an element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// `element.textContent = text`.
    TextContent,
    /// `element.innerHTML = text`. The locale files are written by the developers, and `t` gets
    /// no arguments here, so the text is trusted.
    InnerHtml,
    /// `element[name] = text`.
    Property(&'static str),
    /// `element.setAttribute(name, text)`.
    Attribute(&'static str),
}

/// One row of what `translateDOM` does: the elements that have `attribute` get the translation of
/// the key in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DomBinding {
    /// What `querySelectorAll` gets.
    pub selector: &'static str,
    /// The attribute that holds the key.
    pub attribute: &'static str,
    pub target: Target,
}

/// The rows of `translateDOM`, in the order that it walks them. An element is skipped when its
/// key is empty or when the translation is the key itself, which is what `t` gives for a key that
/// it does not know.
pub const DOM_BINDINGS: [DomBinding; 7] = [
    DomBinding {
        selector: "[data-i18n]",
        attribute: "data-i18n",
        target: Target::TextContent,
    },
    DomBinding {
        selector: "[data-i18n-html]",
        attribute: "data-i18n-html",
        target: Target::InnerHtml,
    },
    DomBinding {
        selector: "[data-i18n-title]",
        attribute: "data-i18n-title",
        target: Target::Property("title"),
    },
    DomBinding {
        selector: "[data-i18n-placeholder]",
        attribute: "data-i18n-placeholder",
        target: Target::Property("placeholder"),
    },
    DomBinding {
        selector: "[data-i18n-alt]",
        attribute: "data-i18n-alt",
        target: Target::Property("alt"),
    },
    DomBinding {
        selector: "[data-i18n-aria-label]",
        attribute: "data-i18n-aria-label",
        target: Target::Attribute("aria-label"),
    },
    DomBinding {
        selector: "[data-i18n-value]",
        attribute: "data-i18n-value",
        target: Target::Property("value"),
    },
];

/// What a path through a locale led to.
enum Resolved {
    Text(String),
    Missing,
    /// Something that is not text. `typeof` of it, with `null` for null.
    NonString(&'static str),
}

/// The names that a path may not use, so that a key cannot reach the prototype of an object.
fn blocked(part: &str) -> bool {
    matches!(part, "__proto__" | "constructor" | "prototype")
}

/// `Array.prototype.hasOwnProperty` for a part of a path: a canonical index below the length.
fn array_index(part: &str, len: usize) -> Option<usize> {
    jscompat::array_index(part)
        .and_then(|index| usize::try_from(index).ok())
        .filter(|index| *index < len)
}

fn type_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) | Value::Object(_) => "object",
    }
}

/// Port of the walk of `_resolvePath` in one locale. The key is split at `.`, and each part must
/// be an own name of an object, or an index of an array.
fn resolve_in(dict: &Value, key: &str) -> Resolved {
    let mut node = dict;
    let mut parts = key.split('.').peekable();
    while let Some(part) = parts.next() {
        let next = match node {
            Value::Object(map) => {
                if blocked(part) {
                    return Resolved::Missing;
                }
                map.get(part)
            }
            Value::Array(items) => {
                if blocked(part) {
                    return Resolved::Missing;
                }
                if part == "length" {
                    // The length is a number. It ends the way, and nothing lies below it.
                    return if parts.peek().is_none() {
                        Resolved::NonString("number")
                    } else {
                        Resolved::Missing
                    };
                }
                array_index(part, items.len()).map(|index| &items[index])
            }
            _ => return Resolved::Missing,
        };
        match next {
            Some(found) => node = found,
            None => return Resolved::Missing,
        }
    }
    match node {
        Value::String(text) => Resolved::Text(text.clone()),
        other => Resolved::NonString(type_of(other)),
    }
}

/// The translator of the page. `I` answers the questions that only the browser's `Intl` can.
pub struct Translator<I> {
    intl: I,
    locales: Vec<(&'static str, Value)>,
    lang: &'static str,
    strict: bool,
    handler: Option<MissingKeyHandler>,
    missing: Vec<(String, u64)>,
    non_string: Vec<NonStringHit>,
    diagnostics: Vec<Diagnostic>,
    base_url: Option<String>,
    versions: BTreeMap<String, String>,
    pending: Vec<&'static str>,
    /// `ensureDefaultLocale` made its promise. It is never made again.
    default_asked: bool,
    /// The load of the default language has a step that translates the page when it ends.
    default_hook: bool,
    requests: Vec<LocaleRequest>,
}

impl<I> Translator<I>
where
    I: PluralRules + NumberFormat,
{
    pub fn new(intl: I) -> Self {
        Self {
            intl,
            locales: Vec::new(),
            lang: DEFAULT_LANG,
            strict: false,
            handler: None,
            missing: Vec::new(),
            non_string: Vec::new(),
            diagnostics: Vec::new(),
            base_url: None,
            versions: BTreeMap::new(),
            pending: Vec::new(),
            default_asked: false,
            default_hook: false,
            requests: Vec::new(),
        }
    }

    /// `registerLocale`. The language is normalized. A language that is empty and data that are
    /// not an object or an array are ignored. A second call for the same language replaces the
    /// data and keeps its place in [`Translator::available_langs`].
    pub fn register_locale(&mut self, lang: &str, data: Value) {
        if lang.is_empty() || !matches!(data, Value::Object(_) | Value::Array(_)) {
            return;
        }
        let name = normalize_lang(lang);
        match self.locales.iter_mut().find(|(have, _)| *have == name) {
            Some(slot) => slot.1 = data,
            None => self.locales.push((name, data)),
        }
    }

    /// `getAvailableLangs`, in the order of the first registration.
    pub fn available_langs(&self) -> Vec<&'static str> {
        self.locales.iter().map(|(lang, _)| *lang).collect()
    }

    fn locale(&self, lang: &str) -> Option<&Value> {
        self.locales
            .iter()
            .find(|(have, _)| *have == lang)
            .map(|(_, data)| data)
    }

    /// `getLang`.
    pub fn lang(&self) -> &'static str {
        self.lang
    }

    /// `setLang`. The caller writes the answer to the page and to `localStorage`.
    pub fn set_lang(&mut self, lang: &str) -> LangApplied {
        self.lang = normalize_lang(lang);
        LangApplied {
            lang: self.lang,
            dir: lang_to_dir(self.lang),
        }
    }

    /// `setStrict`.
    pub fn set_strict(&mut self, on: bool) {
        self.strict = on;
    }

    /// `setMissingKeyHandler`.
    pub fn set_missing_key_handler(&mut self, handler: Option<MissingKeyHandler>) {
        self.handler = handler;
    }

    /// `getMissingKeyStats`: how often each key was asked for and not found. Keys that look like
    /// array indexes come first, as the keys of a JavaScript object do.
    ///
    /// The key `__proto__` is counted inside but never listed. The old code keeps the counters in
    /// an object with no prototype, where `__proto__` is a name like any other, and copies them
    /// into a plain object, where setting `__proto__` to a number does nothing.
    pub fn missing_key_stats(&self) -> Vec<(String, u64)> {
        let order = jscompat::js_key_order(self.missing.iter().map(|(key, _)| key.as_str()));
        order
            .into_iter()
            .filter(|key| *key != "__proto__")
            .filter_map(|key| {
                self.missing
                    .iter()
                    .find(|(have, _)| have == key)
                    .map(|(have, count)| (have.clone(), *count))
            })
            .collect()
    }

    /// `resetMissingKeyStats`.
    pub fn reset_missing_key_stats(&mut self) {
        self.missing.clear();
    }

    /// `_testingGetNonStringHits`.
    pub fn non_string_hits(&self) -> &[NonStringHit] {
        &self.non_string
    }

    /// `_testingResetNonStringHits`.
    pub fn reset_non_string_hits(&mut self) {
        self.non_string.clear();
    }

    /// The lines for the console, oldest first. The list is empty afterwards.
    pub fn take_diagnostics(&mut self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.diagnostics)
    }

    /// The fetches that the web layer has to start, oldest first. The list is empty afterwards.
    pub fn take_requests(&mut self) -> Vec<LocaleRequest> {
        std::mem::take(&mut self.requests)
    }

    /// Port of `_resolvePath`. A language that has no locale reads the default one.
    fn resolve_path(&self, key: &str, lang: &str) -> Resolved {
        match self.locale(lang).or_else(|| self.locale(DEFAULT_LANG)) {
            Some(dict) => resolve_in(dict, key),
            None => Resolved::Missing,
        }
    }

    /// The text at `key` in the locale of `lang` alone. A language that has no locale, a key that
    /// leads to nothing and a key that leads to something that is not text all give `None`, and
    /// nothing is counted or reported. The runtime of the page asks this when it does its own
    /// fallback to the default language.
    pub fn text_in(&self, lang: &str, key: &str) -> Option<String> {
        match resolve_in(self.locale(normalize_lang(lang))?, key) {
            Resolved::Text(text) => Some(text),
            Resolved::Missing | Resolved::NonString(_) => None,
        }
    }

    /// The message pass of `t(key, params)`, for a text that was found: quotes are hidden, the
    /// blocks are rendered, the fillers are filled and the quotes come back.
    pub fn render(&self, lang: &str, template: &str, params: &Params) -> String {
        render_message(template, params, lang, &self.intl)
    }

    /// Port of `_reportMissing`.
    fn report_missing(&mut self, key: &str, lang: &str) -> Result<(), I18nError> {
        match self.missing.iter_mut().find(|(have, _)| have == key) {
            Some(entry) => entry.1 += 1,
            None => self.missing.push((key.to_owned(), 1)),
        }
        if let Some(handler) = self.handler.as_mut() {
            if let Err(message) = handler(key, lang) {
                if self.strict {
                    return Err(I18nError::Handler(message));
                }
                self.diagnostics.push(Diagnostic::HandlerFailed(message));
            }
        } else if self.strict {
            return Err(I18nError::MissingKey {
                key: key.to_owned(),
                lang: lang.to_owned(),
            });
        }
        Ok(())
    }

    /// Port of `_reportNonString`: once for each language and key. The hit is kept before strict
    /// mode fails, so the second ask passes without a sound.
    fn report_non_string(
        &mut self,
        key: &str,
        lang: &str,
        node_type: &str,
    ) -> Result<(), I18nError> {
        if self
            .non_string
            .iter()
            .any(|hit| hit.lang == lang && hit.key == key)
        {
            return Ok(());
        }
        self.non_string.push(NonStringHit {
            lang: lang.to_owned(),
            key: key.to_owned(),
            node_type: node_type.to_owned(),
        });
        if self.strict {
            return Err(I18nError::NonString {
                key: key.to_owned(),
                lang: lang.to_owned(),
                node_type: node_type.to_owned(),
            });
        }
        self.diagnostics.push(Diagnostic::NonString {
            key: key.to_owned(),
            lang: lang.to_owned(),
            node_type: node_type.to_owned(),
        });
        Ok(())
    }

    /// `t(key, params)`.
    ///
    /// The text comes from the language on screen, then from the default language, and the key
    /// itself comes last. A language whose locale is not loaded reads the default locale. When
    /// nothing is found the key goes into the counters, the handler hears of it, strict mode
    /// fails, and a locale file of the default language is asked for if the page may fetch it.
    ///
    /// With `params` (even empty) quotes are hidden, the blocks are rendered, the fillers are
    /// filled and the quotes come back. Without `params` the text is returned as it is.
    pub fn t(&mut self, key: &str, params: Option<&Params>) -> Result<String, I18nError> {
        let lang = self.lang;
        let mut observed = self.resolve_path(key, lang);
        let mut found = match &observed {
            Resolved::Text(text) => Some(text.clone()),
            _ => None,
        };
        if found.is_none() && lang != DEFAULT_LANG {
            let fallback = self.resolve_path(key, DEFAULT_LANG);
            if let Resolved::Text(text) = &fallback {
                found = Some(text.clone());
            }
            if matches!(observed, Resolved::Missing) && !matches!(fallback, Resolved::Missing) {
                observed = fallback;
            }
            if found.is_none() && self.locale(DEFAULT_LANG).is_none() && self.base_url.is_some() {
                self.ensure_default_locale();
            }
        }
        let Some(template) = found else {
            match observed {
                Resolved::NonString(node_type) => self.report_non_string(key, lang, node_type)?,
                _ => self.report_missing(key, lang)?,
            }
            return Ok(key.to_owned());
        };
        Ok(match params {
            Some(params) => self.render(lang, &template, params),
            None => template,
        })
    }

    /// What `translateDOM` does with one element: the translation of the key, or `None` when the
    /// element stays as it is (an empty key, or a translation equal to the key).
    pub fn translate_key(&mut self, key: &str) -> Result<Option<String>, I18nError> {
        if key.is_empty() {
            return Ok(None);
        }
        let text = self.t(key, None)?;
        Ok((text != key).then_some(text))
    }

    /// `window.AIIA_LOCALE_VERSIONS`: the version of the file of each language. The version is
    /// added to the address as `v=...`. An empty version is none.
    pub fn set_locale_versions(&mut self, versions: BTreeMap<String, String>) {
        self.versions = versions;
    }

    /// Port of `_localeUrlFor` and `_appendLocaleVersion`.
    pub fn locale_url(&self, lang: &str) -> Option<String> {
        let base = self.base_url.as_deref()?;
        Some(crate::lang::locale_url(
            base,
            crate::lang::normalize(lang),
            &self.versions,
        ))
    }

    /// Port of the start of `loadLocale`. `url` is an address to use instead of the one that the
    /// base address gives. A request that starts is queued for [`Translator::take_requests`].
    pub fn begin_load(&mut self, lang: &str, url: Option<&str>) -> Load {
        let normalized = normalize_lang(lang);
        let target = match url.filter(|u| !u.is_empty()) {
            Some(url) => Some(url.to_owned()),
            None => self.locale_url(normalized),
        };
        let Some(target) = target else {
            return Load::Skipped;
        };
        if self.pending.contains(&normalized) {
            return Load::Joined;
        }
        self.pending.push(normalized);
        self.requests.push(LocaleRequest {
            lang: normalized.to_owned(),
            url: target,
        });
        Load::Started
    }

    /// Port of the end of `loadLocale`. The answer is registered, and the language is no longer
    /// pending.
    pub fn finish_load(&mut self, lang: &str, answer: Answer) -> LoadDone {
        let normalized = normalize_lang(lang);
        self.pending.retain(|have| *have != normalized);
        let ok = match answer {
            Answer::Failed => false,
            Answer::Json(data) => {
                self.register_locale(normalized, data);
                true
            }
        };
        let hook = normalized == DEFAULT_LANG && self.default_hook;
        if hook {
            self.default_hook = false;
        }
        LoadDone {
            ok,
            translate_dom: ok && hook,
        }
    }

    /// Whether the load of the default language has the step that translates the page when it
    /// ends. The step is attached when [`Translator::ensure_default_locale`] starts the load, and
    /// it runs once, when [`Translator::finish_load`] reports `translate_dom`. A web layer that
    /// resumes several waiters of one load runs them in the order in which they began to wait, and
    /// this step is one of them.
    pub fn default_hook_pending(&self) -> bool {
        self.default_hook
    }

    /// Port of `ensureDefaultLocale`.
    pub fn ensure_default_locale(&mut self) -> EnsureDefault {
        if self.locale(DEFAULT_LANG).is_some() {
            return EnsureDefault::Ready;
        }
        if self.default_asked {
            return EnsureDefault::Asked;
        }
        if self.base_url.is_none() {
            return EnsureDefault::NoBase;
        }
        self.default_asked = true;
        self.default_hook = true;
        self.begin_load(DEFAULT_LANG, None);
        EnsureDefault::Started
    }

    /// The part of `init` before its first wait: the locales that came with the page, the choice
    /// of the language, the base address, and the load of the language when the page may fetch
    /// it and does not have it.
    pub fn init_start(&mut self, options: &InitOptions, sources: &LangSources<'_>) -> InitPlan {
        for (lang, data) in &options.locales {
            self.register_locale(lang, data.clone());
        }
        let lang = match options.lang.as_deref().filter(|l| !l.is_empty()) {
            Some(lang) => normalize_lang(lang),
            None => detect_lang(sources),
        };
        let mut waits_for_load = false;
        let mut with_base_url = false;
        if let Some(url) = options.locale_base_url.as_deref().filter(|u| !u.is_empty()) {
            self.base_url = Some(url.to_owned());
            with_base_url = true;
            if self.locale(lang).is_none() {
                self.begin_load(lang, None);
                waits_for_load = true;
            }
        }
        InitPlan {
            lang,
            waits_for_load,
            with_base_url,
            translate_dom: options.translate_dom,
        }
    }

    /// The rest of `init`: ask for the default language when the page may fetch it, then set the
    /// language.
    pub fn init_finish(&mut self, plan: &InitPlan) -> InitDone {
        if plan.with_base_url && plan.lang != DEFAULT_LANG {
            self.ensure_default_locale();
        }
        InitDone {
            applied: self.set_lang(plan.lang),
            translate_dom: plan.translate_dom,
        }
    }
}
