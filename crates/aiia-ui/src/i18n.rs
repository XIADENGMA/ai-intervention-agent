//! The runtime of the page translations: the part of `i18n.js` that works once the tables exist.
//!
//! Replaces `i18n.js:540-955`: `registerLocale`, `setLang`, `t`, `translateDOM`, `loadLocale`,
//! `ensureDefaultLocale`, `init`, and the language half of `_handleLanguageSelectChange`
//! (`settings-manager.js:2154-2191`).
//!
//! The tables and the lookup in them are behind [`Lookup`]. [`FlatCatalog`] is a stopgap that
//! finds a dotted key and returns the stored text. It renders no ICU and no `{{name}}`. The real
//! lookup is `aiia-ui-core::i18n` of the composer slice. Connecting it takes one `impl Lookup`
//! for its table type:
//!
//! - `has` and `langs`: which tables are registered, in the order of registration.
//! - `register`: store a table. The caller has checked that it is an object or an array.
//! - `get`: the string at a dotted key, or `None` for a missing key, a path through a string, a
//!   blocked name (`__proto__`, `constructor`, `prototype`) or a node that is not a string.
//! - `render`: the ICU and `{{name}}` pass of `t(key, params)`. The default returns the text as
//!   it is.
//!
//! Language and `<html>` attributes are written by [`I18n::set_lang`] at once, not by an effect
//! on the `lang` signal, because the old `setLang` is synchronous and its callers translate the
//! page in the next line.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::future::ready;
use std::rc::Rc;

use aiia_ui_core::lang::{Hints, Lang, detect, locale_url, normalize};
use aiia_ui_web::dom::{self, TrustedHtml};
use aiia_ui_web::env;
use aiia_ui_web::events::{self, Listener};
use aiia_ui_web::http::{Http, HttpRequest};
use aiia_ui_web::spawn::Spawner;
use aiia_ui_web::storage::Store;
use futures_util::future::{FutureExt, LocalBoxFuture, Shared};
use leptos::prelude::*;
use serde_json::Value;
use wasm_bindgen::JsValue;
use web_sys::Element;

use crate::app_ctx::AppCtx;
use crate::seams::{Args, LangHooks, SwitchHook, Translate};

/// The `localStorage` key that `detectLang` reads. Nothing in the page writes it.
pub const DETECT_KEY: &str = "aiia_i18n_lang";

/// The `localStorage` key that `setLang` writes and `offline.html` reads, because that page
/// cannot ask the server which language the page shows.
pub const PAGE_LANGUAGE_KEY: &str = "aiia-page-language";

/// Where the server serves the locale files.
pub const LOCALE_BASE_URL: &str = "/static/locales";

/// The tables and the lookup in them.
pub trait Lookup {
    fn has(&self, lang: Lang) -> bool;
    /// The registered languages, in the order of their first registration.
    fn langs(&self) -> Vec<Lang>;
    /// Store a table. A table that exists is replaced and keeps its place in the order.
    fn register(&mut self, lang: Lang, table: Value);
    /// The string at the dotted `key` of the table of `lang`.
    fn get(&self, lang: Lang, key: &str) -> Option<String>;
    /// The ICU and mustache pass of `t(key, params)`.
    fn render(&self, _lang: Lang, raw: &str, _args: &Args) -> String {
        raw.to_owned()
    }
}

/// Tables in a vector, and a key lookup that follows the rules of `_resolvePath`
/// (`i18n.js:561`).
#[derive(Debug, Default)]
pub struct FlatCatalog {
    tables: Vec<(Lang, Value)>,
}

impl FlatCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    fn table(&self, lang: Lang) -> Option<&Value> {
        self.tables
            .iter()
            .find(|(have, _)| *have == lang)
            .map(|(_, table)| table)
    }
}

/// An own property of an object or an array, as `hasOwnProperty` and `node[part]` see it. An
/// array has its indices, written in canonical form, and nothing a key can name.
fn own<'a>(node: &'a Value, part: &str) -> Option<&'a Value> {
    match node {
        Value::Object(map) => map.get(part),
        Value::Array(items) => {
            let index: usize = part.parse().ok()?;
            if index.to_string() != part {
                return None;
            }
            items.get(index)
        }
        _ => None,
    }
}

impl Lookup for FlatCatalog {
    fn has(&self, lang: Lang) -> bool {
        self.table(lang).is_some()
    }

    fn langs(&self) -> Vec<Lang> {
        self.tables.iter().map(|(lang, _)| *lang).collect()
    }

    fn register(&mut self, lang: Lang, table: Value) {
        match self.tables.iter_mut().find(|(have, _)| *have == lang) {
            Some(slot) => slot.1 = table,
            None => self.tables.push((lang, table)),
        }
    }

    fn get(&self, lang: Lang, key: &str) -> Option<String> {
        let mut node = self.table(lang)?;
        for part in key.split('.') {
            if matches!(part, "__proto__" | "constructor" | "prototype") {
                return None;
            }
            node = own(node, part)?;
        }
        node.as_str().map(str::to_owned)
    }
}

/// An element that carries `data-i18n*` attributes.
pub trait I18nNode {
    fn attr(&self, name: &str) -> Option<String>;
    /// `textContent = text`.
    fn set_text(&self, text: &str);
    /// `innerHTML = html`.
    fn set_html(&self, html: &str);
    /// `element[name] = value`.
    fn set_property(&self, name: &str, value: &str);
    fn set_attribute(&self, name: &str, value: &str);
}

/// Everything the language code reads from the page and writes to it, except storage.
pub trait LangPage {
    /// `document.querySelectorAll(selector)`, in document order, for a selector of the form
    /// `[attribute]`.
    fn nodes(&self, selector: &str) -> Vec<Rc<dyn I18nNode>>;
    /// `document.documentElement.lang` and `.dir`.
    fn write_html(&self, lang: &str, dir: &str);
    /// Fire `aiia:langchange` at `window`, with `{lang}` as the detail.
    fn announce(&self, lang: Lang);
    /// The `lang` parameter of the page address.
    fn query_lang(&self) -> Option<String>;
    /// `window.__AIIA_I18N_LANG`.
    fn global_lang(&self) -> Option<String>;
    /// `navigator.language`.
    fn navigator_lang(&self) -> Option<String>;
}

/// How a `data-i18n-*` attribute reaches its element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Property(&'static str),
    Attribute(&'static str),
}

/// The attribute bindings of `translateDOM`, in the order that it applies them
/// (`i18n.js:795`).
const ATTRIBUTE_BINDINGS: [(&str, Target); 5] = [
    ("data-i18n-title", Target::Property("title")),
    ("data-i18n-placeholder", Target::Property("placeholder")),
    ("data-i18n-alt", Target::Property("alt")),
    ("data-i18n-aria-label", Target::Attribute("aria-label")),
    ("data-i18n-value", Target::Property("value")),
];

/// `translateDOM`: write the translation of each key into its element. The text goes first, then
/// the HTML, then the five attributes. An element with an empty key stays as it is, and so does
/// one whose translation is the key itself, which means that no table has the key.
pub fn translate_page(page: &dyn LangPage, t: &dyn Fn(&str) -> String) {
    let translated = |node: &Rc<dyn I18nNode>, attribute: &str| -> Option<String> {
        let key = node.attr(attribute).filter(|key| !key.is_empty())?;
        let value = t(&key);
        (value != key).then_some(value)
    };
    for node in page.nodes("[data-i18n]") {
        if let Some(value) = translated(&node, "data-i18n") {
            node.set_text(&value);
        }
    }
    for node in page.nodes("[data-i18n-html]") {
        // AIIA-XSS-SAFE: `data-i18n-html` is an explicit opt-in. The value comes from a locale
        // file that the developers control, and `t` gets no user parameters here.
        if let Some(value) = translated(&node, "data-i18n-html") {
            node.set_html(&value);
        }
    }
    for (attribute, target) in ATTRIBUTE_BINDINGS {
        for node in page.nodes(&format!("[{attribute}]")) {
            if let Some(value) = translated(&node, attribute) {
                match target {
                    Target::Property(name) => node.set_property(name, &value),
                    Target::Attribute(name) => node.set_attribute(name, &value),
                }
            }
        }
    }
}

/// A future that several callers can wait on. The first one that polls it drives it.
pub type LoadFuture = Shared<LocalBoxFuture<'static, bool>>;

fn done(value: bool) -> LoadFuture {
    ready(value).boxed_local().shared()
}

/// What `init` is told.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InitOptions {
    /// The language to use. `None` and the empty string both mean: detect it.
    pub lang: Option<String>,
    /// Where the locale files are. Without it nothing is fetched.
    pub locale_base_url: Option<String>,
    /// Translate the page when the language is set. The page always does.
    pub translate_dom: bool,
}

/// What a language switch ended as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchOutcome {
    /// The page shows the language now.
    Applied(Lang),
    /// A newer switch started while this one waited, so this one did nothing.
    Superseded,
}

/// What an `after_switch` hook is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchEvent {
    /// The value of the select: `auto` or a language code.
    pub value: String,
    pub lang: Lang,
}

/// The parts that [`I18n`] works with.
pub struct Parts {
    pub lang: RwSignal<Lang>,
    pub lookup: Box<dyn Lookup>,
    pub page: Rc<dyn LangPage>,
    pub http: Rc<dyn Http>,
    pub store: Rc<dyn Store>,
    pub spawner: Rc<dyn Spawner>,
    /// `window.AIIA_LOCALE_VERSIONS`: the version of each locale file by language code.
    pub versions: BTreeMap<String, String>,
}

type Hook = Rc<dyn Fn(&SwitchEvent)>;

struct Inner {
    lang: RwSignal<Lang>,
    lookup: RefCell<Box<dyn Lookup>>,
    page: Rc<dyn LangPage>,
    http: Rc<dyn Http>,
    store: Rc<dyn Store>,
    spawner: Rc<dyn Spawner>,
    versions: BTreeMap<String, String>,
    base_url: RefCell<Option<String>>,
    pending: RefCell<HashMap<Lang, LoadFuture>>,
    default_load: RefCell<Option<LoadFuture>>,
    epoch: Cell<u64>,
    hooks: RefCell<Vec<Hook>>,
    closed: Cell<bool>,
}

/// The translation runtime. Clones share one state.
#[derive(Clone)]
pub struct I18n {
    inner: Rc<Inner>,
}

impl I18n {
    pub fn new(parts: Parts) -> Self {
        Self {
            inner: Rc::new(Inner {
                lang: parts.lang,
                lookup: RefCell::new(parts.lookup),
                page: parts.page,
                http: parts.http,
                store: parts.store,
                spawner: parts.spawner,
                versions: parts.versions,
                base_url: RefCell::new(None),
                pending: RefCell::default(),
                default_load: RefCell::new(None),
                epoch: Cell::new(0),
                hooks: RefCell::default(),
                closed: Cell::new(false),
            }),
        }
    }

    /// Stop writing. After the page is torn down, a locale file may still arrive and an old
    /// switch may still wake. They must find the signal and the page gone, so every write
    /// checks this first. The hooks go too, since they may hold parts of the context.
    pub fn close(&self) {
        self.inner.closed.set(true);
        self.inner.hooks.borrow_mut().clear();
    }

    /// The runtime of the page `ctx` describes. The language goes into `ctx.lang`.
    pub fn for_ctx(
        ctx: &AppCtx,
        page: Rc<dyn LangPage>,
        lookup: Box<dyn Lookup>,
        versions: BTreeMap<String, String>,
    ) -> Self {
        Self::new(Parts {
            lang: ctx.lang,
            lookup,
            page,
            http: ctx.http(),
            store: ctx.local(),
            spawner: ctx.spawner(),
            versions,
        })
    }

    /// `getLang`.
    pub fn lang(&self) -> Lang {
        self.inner.lang.get_untracked()
    }

    /// `getAvailableLangs`.
    pub fn available(&self) -> Vec<Lang> {
        self.inner.lookup.borrow().langs()
    }

    /// `t(key)` with no parameters.
    pub fn t(&self, key: &str) -> String {
        self.t_args(key, None)
    }

    /// `t(key, params)`. The table of the language on screen answers first, then the English
    /// one. A key that neither has comes back as the key. When English is missing and the
    /// runtime knows where to fetch it, the fetch starts.
    pub fn t_args(&self, key: &str, args: Option<&Args>) -> String {
        let inner = &self.inner;
        let current = self.lang();
        let (raw, fetch_default) = {
            let lookup = inner.lookup.borrow();
            // A language without a table of its own finds nothing in the first lookup and falls
            // through to English. The old script gets there by reading the English table at
            // once, and the answer is the same.
            let mut raw = lookup.get(current, key);
            if raw.is_none() && current != Lang::DEFAULT {
                raw = lookup.get(Lang::DEFAULT, key);
            }
            // The script asks for English only when the language on screen is another one. On
            // an English page that has no table, a missing key is just a missing key.
            let fetch_default = raw.is_none()
                && current != Lang::DEFAULT
                && !lookup.has(Lang::DEFAULT)
                && inner.base_url.borrow().is_some();
            let raw = match (raw, args) {
                (Some(raw), Some(args)) => Some(lookup.render(current, &raw, args)),
                (raw, _) => raw,
            };
            (raw, fetch_default)
        };
        if fetch_default {
            self.start_default_locale();
        }
        raw.unwrap_or_else(|| key.to_owned())
    }

    /// `registerLocale(lang, data)`. A name that is empty and data that is not an object or an
    /// array are ignored, as the script ignores them.
    pub fn register_locale(&self, lang: &str, data: Value) {
        if lang.is_empty() || !matches!(data, Value::Object(_) | Value::Array(_)) {
            return;
        }
        self.inner
            .lookup
            .borrow_mut()
            .register(normalize(lang), data);
    }

    /// `setLang(lang)`: remember the language, write `<html lang dir>` and leave the code for
    /// `offline.html`. Gives the language that the name came to.
    pub fn set_lang(&self, raw: &str) -> Lang {
        let inner = &self.inner;
        let lang = normalize(raw);
        if inner.closed.get() {
            return lang;
        }
        inner.lang.set(lang);
        inner.page.write_html(lang.code(), lang.dir());
        // A browser that refuses the write is a page that works without `offline.html` support.
        inner.store.set(PAGE_LANGUAGE_KEY, lang.code());
        lang
    }

    /// `translateDOM()`.
    pub fn translate_dom(&self) {
        if self.inner.closed.get() {
            return;
        }
        translate_page(&*self.inner.page, &|key| self.t(key));
    }

    /// `detectLang()`: the query, the stored value, the global, then the browser.
    pub fn detect(&self) -> Lang {
        let inner = &self.inner;
        let query = inner.page.query_lang();
        let stored = inner.store.get(DETECT_KEY);
        let global = inner.page.global_lang();
        let navigator = inner.page.navigator_lang();
        detect(&Hints {
            query: query.as_deref(),
            stored: stored.as_deref(),
            global: global.as_deref(),
            navigator: navigator.as_deref(),
        })
    }

    fn locale_url_of(&self, lang: Lang) -> Option<String> {
        let base = self.inner.base_url.borrow().clone()?;
        Some(locale_url(&base, lang, &self.inner.versions))
    }

    /// `loadLocale(lang)`: fetch the file and register it. Gives `true` when the file came and
    /// was JSON, `false` otherwise. A second call while the first is on its way waits for the
    /// first and sends no second request.
    pub fn load_locale(&self, lang: Lang) -> LoadFuture {
        let inner = &self.inner;
        let Some(url) = self.locale_url_of(lang) else {
            return done(false);
        };
        if let Some(pending) = inner.pending.borrow().get(&lang) {
            return pending.clone();
        }
        let me = self.clone();
        let future = async move {
            let ok = me.fetch_locale(lang, &url).await;
            me.inner.pending.borrow_mut().remove(&lang);
            ok
        }
        .boxed_local()
        .shared();
        inner.pending.borrow_mut().insert(lang, future.clone());
        future
    }

    async fn fetch_locale(&self, lang: Lang, url: &str) -> bool {
        let Ok(response) = self.inner.http.send(HttpRequest::get(url)).await else {
            return false;
        };
        if !response.ok() {
            return false;
        }
        let Ok(data) = response.json::<Value>() else {
            return false;
        };
        self.register_locale(lang.code(), data);
        true
    }

    /// `ensureDefaultLocale()`: make sure that English is there. The first call starts the load
    /// and every later call gets the same answer, also after a failure, as in the script.
    pub fn ensure_default_locale(&self) -> LoadFuture {
        let inner = &self.inner;
        if inner.lookup.borrow().has(Lang::DEFAULT) {
            return done(true);
        }
        if let Some(started) = inner.default_load.borrow().clone() {
            return started;
        }
        if inner.base_url.borrow().is_none() {
            return done(false);
        }
        let me = self.clone();
        let future = async move {
            let ok = me.load_locale(Lang::DEFAULT).await;
            if ok {
                me.translate_dom();
            }
            ok
        }
        .boxed_local()
        .shared();
        *inner.default_load.borrow_mut() = Some(future.clone());
        future
    }

    /// Start `ensure_default_locale` and let it run without anybody waiting for it.
    fn start_default_locale(&self) {
        let started = self.ensure_default_locale();
        self.inner.spawner.spawn(Box::pin(async move {
            started.await;
        }));
    }

    /// `init(options)`: pick the language, load its table, set it and translate the page.
    pub async fn init(&self, options: InitOptions) {
        let lang = match options.lang.as_deref().filter(|raw| !raw.is_empty()) {
            Some(raw) => normalize(raw),
            None => self.detect(),
        };
        if let Some(base) = options.locale_base_url.filter(|base| !base.is_empty()) {
            *self.inner.base_url.borrow_mut() = Some(base);
            if !self.inner.lookup.borrow().has(lang) {
                self.load_locale(lang).await;
            }
            if lang != Lang::DEFAULT {
                self.start_default_locale();
            }
        }
        self.set_lang(lang.code());
        if options.translate_dom {
            self.translate_dom();
        }
    }

    /// The language half of `_handleLanguageSelectChange`. `value` is what the select holds:
    /// `auto` or a language code. The tables that the language needs are loaded first. If
    /// another switch starts meanwhile, this one stops where it is and the newer one wins.
    pub async fn switch(&self, value: &str) -> SwitchOutcome {
        let epoch = self.begin_switch();
        self.run_switch(epoch, value).await
    }

    /// The part of a switch that the old script runs before its first `await`: it takes the
    /// next number, and from then on every older switch is overtaken.
    fn begin_switch(&self) -> u64 {
        let epoch = self.inner.epoch.get() + 1;
        self.inner.epoch.set(epoch);
        epoch
    }

    async fn run_switch(&self, epoch: u64, value: &str) -> SwitchOutcome {
        let inner = &self.inner;
        let superseded = || inner.epoch.get() != epoch;

        let target = if value == "auto" {
            self.detect()
        } else {
            normalize(value)
        };
        if !inner.lookup.borrow().has(target) {
            self.load_locale(target).await;
            if superseded() {
                return SwitchOutcome::Superseded;
            }
        }
        if target != Lang::DEFAULT && !inner.lookup.borrow().has(Lang::DEFAULT) {
            self.load_locale(Lang::DEFAULT).await;
            if superseded() {
                return SwitchOutcome::Superseded;
            }
        }
        if superseded() || inner.closed.get() {
            return SwitchOutcome::Superseded;
        }
        self.set_lang(target.code());
        self.translate_dom();
        inner.page.announce(target);
        // A listener of `aiia:langchange` may have started another switch.
        if superseded() {
            return SwitchOutcome::Superseded;
        }
        let event = SwitchEvent {
            value: value.to_owned(),
            lang: target,
        };
        let hooks: Vec<Hook> = inner.hooks.borrow().clone();
        for hook in hooks {
            hook(&event);
        }
        SwitchOutcome::Applied(target)
    }

    /// Run [`I18n::switch`] without anybody waiting for it, as the select does. The switch takes
    /// its number at once and not when the spawner first polls it. The old script does the same,
    /// since an async function runs up to its first `await` when it is called. A listener of
    /// `aiia:langchange` that starts a switch therefore overtakes the switch that announced.
    pub fn switch_in_background(&self, value: String) {
        let epoch = self.begin_switch();
        let me = self.clone();
        self.inner.spawner.spawn(Box::pin(async move {
            me.run_switch(epoch, &value).await;
        }));
    }

    /// Call `hook` after each switch that was not overtaken. The settings dialog uses it to save
    /// the preference on the server: only the newest choice may become the preference.
    pub fn after_switch(&self, hook: impl Fn(&SwitchEvent) + 'static) {
        self.inner.hooks.borrow_mut().push(Rc::new(hook));
    }
}

impl LangHooks for I18n {
    fn after_switch(&self, hook: SwitchHook) {
        I18n::after_switch(self, hook);
    }
}

impl Translate for I18n {
    fn lang(&self) -> Lang {
        I18n::lang(self)
    }

    fn t(&self, key: &str, args: Option<&Args>) -> String {
        self.t_args(key, args)
    }
}

/// One element of the page.
struct WebNode(Element);

impl I18nNode for WebNode {
    fn attr(&self, name: &str) -> Option<String> {
        dom::attr(&self.0, name)
    }

    fn set_text(&self, text: &str) {
        dom::set_text(&self.0, text);
    }

    fn set_html(&self, html: &str) {
        dom::set_html(&self.0, &TrustedHtml::new(html));
    }

    fn set_property(&self, name: &str, value: &str) {
        dom::set_property(&self.0, name, value);
    }

    fn set_attribute(&self, name: &str, value: &str) {
        dom::set_attr(&self.0, name, value);
    }
}

/// The page and the browser.
#[derive(Debug, Clone, Copy, Default)]
pub struct WebLangPage;

impl LangPage for WebLangPage {
    fn nodes(&self, selector: &str) -> Vec<Rc<dyn I18nNode>> {
        dom::query_all(selector)
            .into_iter()
            .map(|element| Rc::new(WebNode(element)) as Rc<dyn I18nNode>)
            .collect()
    }

    fn write_html(&self, lang: &str, dir: &str) {
        if let Some(root) = dom::document_element() {
            dom::set_attr(&root, "lang", lang);
            dom::set_attr(&root, "dir", dir);
        }
    }

    fn announce(&self, lang: Lang) {
        let detail = js_sys::Object::new();
        let set = js_sys::Reflect::set(
            &detail,
            &JsValue::from_str("lang"),
            &JsValue::from_str(lang.code()),
        );
        let Ok(window) = dom::window() else { return };
        let sent = set
            .map_err(|error| aiia_ui_web::WebError::from_js(&error))
            .and_then(|_| events::dispatch_custom(&window, "aiia:langchange", &detail));
        if let Err(error) = sent {
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "aiia:langchange was not sent: {error}"
            )));
        }
    }

    fn query_lang(&self) -> Option<String> {
        let search = env::location_search();
        if search.is_empty() {
            return None;
        }
        env::query_param(&search, "lang")
    }

    fn global_lang(&self) -> Option<String> {
        env::window_text("__AIIA_I18N_LANG")
    }

    fn navigator_lang(&self) -> Option<String> {
        env::navigator_language()
    }
}

/// What the inline scripts of the shell leave on `window` for the language code.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageGlobals {
    /// `window.AIIA_CONFIG_LANG`: `auto` or a language code that the server config names.
    pub config_lang: Option<String>,
    /// `window._AIIA_INLINE_LOCALE_LANG` and `_AIIA_INLINE_LOCALE`: the table of the language
    /// that the server rendered the page in.
    pub inline_lang: Option<String>,
    pub inline_locale: Option<Value>,
    /// `window.AIIA_LOCALE_VERSIONS`.
    pub versions: BTreeMap<String, String>,
}

impl PageGlobals {
    pub fn read() -> Self {
        let versions = match env::window_json("AIIA_LOCALE_VERSIONS") {
            Some(Value::Object(map)) => map
                .into_iter()
                .filter_map(|(lang, version)| match version {
                    Value::String(text) => Some((lang, text)),
                    Value::Number(number) => Some((lang, number.to_string())),
                    _ => None,
                })
                .collect(),
            _ => BTreeMap::new(),
        };
        Self {
            config_lang: env::window_text("AIIA_CONFIG_LANG"),
            inline_lang: env::window_text("_AIIA_INLINE_LOCALE_LANG"),
            inline_locale: env::window_json("_AIIA_INLINE_LOCALE"),
            versions,
        }
    }

    /// The options that the inline script of the old shell gave to `init`.
    pub fn init_options(&self) -> InitOptions {
        InitOptions {
            lang: self.config_lang.clone().filter(|lang| lang != "auto"),
            locale_base_url: Some(LOCALE_BASE_URL.to_owned()),
            translate_dom: true,
        }
    }
}

/// Listen to `#language-select` and run a switch when it changes. The guard is kept by the
/// context.
pub fn bind_language_select(ctx: &AppCtx, i18n: &I18n) {
    let els = ctx.els();
    let select = els.language_select.clone();
    let reader = select.clone();
    let i18n = i18n.clone();
    match Listener::add::<web_sys::Event>(&select, "change", move |_| {
        i18n.switch_in_background(reader.value());
    }) {
        Ok(listener) => ctx.keep(listener),
        Err(error) => web_sys::console::warn_1(&JsValue::from_str(&format!(
            "#language-select is not listened to: {error}"
        ))),
    }
}

/// A page for tests: plain nodes, the hints a test sets, and a record of what was written.
pub mod doubles {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use super::*;

    /// An element with attributes, and the writes that the translation pass made to it.
    #[derive(Debug, Default)]
    pub struct FakeNode {
        pub attrs: RefCell<BTreeMap<String, String>>,
        pub text: RefCell<String>,
        pub html: RefCell<String>,
        pub props: RefCell<BTreeMap<String, String>>,
        pub written_attrs: RefCell<BTreeMap<String, String>>,
    }

    impl FakeNode {
        pub fn with_attrs(attrs: &[(&str, &str)], text: &str) -> Rc<Self> {
            let node = Self::default();
            *node.attrs.borrow_mut() = attrs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect();
            *node.text.borrow_mut() = text.to_owned();
            Rc::new(node)
        }
    }

    impl I18nNode for FakeNode {
        fn attr(&self, name: &str) -> Option<String> {
            self.attrs.borrow().get(name).cloned()
        }

        fn set_text(&self, text: &str) {
            *self.text.borrow_mut() = text.to_owned();
        }

        fn set_html(&self, html: &str) {
            *self.html.borrow_mut() = html.to_owned();
        }

        fn set_property(&self, name: &str, value: &str) {
            self.props
                .borrow_mut()
                .insert(name.to_owned(), value.to_owned());
        }

        fn set_attribute(&self, name: &str, value: &str) {
            self.written_attrs
                .borrow_mut()
                .insert(name.to_owned(), value.to_owned());
        }
    }

    /// What a listener of `aiia:langchange` gets to see.
    pub type AnnounceListener = Box<dyn Fn(Lang)>;

    #[derive(Default)]
    pub struct FakeLangPage {
        pub nodes: RefCell<Vec<Rc<FakeNode>>>,
        pub html: RefCell<(String, String)>,
        pub announced: RefCell<Vec<Lang>>,
        pub query: RefCell<Option<String>>,
        pub global: RefCell<Option<String>>,
        pub navigator: RefCell<Option<String>>,
        /// Called inside `announce`, as a listener of the event would be.
        pub on_announce: RefCell<Option<AnnounceListener>>,
    }

    impl LangPage for FakeLangPage {
        fn nodes(&self, selector: &str) -> Vec<Rc<dyn I18nNode>> {
            let attribute = selector.trim_start_matches('[').trim_end_matches(']');
            self.nodes
                .borrow()
                .iter()
                .filter(|node| node.attrs.borrow().contains_key(attribute))
                .map(|node| Rc::clone(node) as Rc<dyn I18nNode>)
                .collect()
        }

        fn write_html(&self, lang: &str, dir: &str) {
            *self.html.borrow_mut() = (lang.to_owned(), dir.to_owned());
        }

        fn announce(&self, lang: Lang) {
            self.announced.borrow_mut().push(lang);
            if let Some(listener) = self.on_announce.borrow().as_ref() {
                listener(lang);
            }
        }

        fn query_lang(&self) -> Option<String> {
            self.query.borrow().clone()
        }

        fn global_lang(&self) -> Option<String> {
            self.global.borrow().clone()
        }

        fn navigator_lang(&self) -> Option<String> {
            self.navigator.borrow().clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use leptos::reactive::owner::Owner;
    use serde_json::json;

    use super::doubles::{FakeLangPage, FakeNode};
    use super::*;
    use crate::app_ctx::Handles;

    struct Fixture {
        i18n: I18n,
        page: Rc<FakeLangPage>,
        handles: Handles,
        ctx: AppCtx,
    }

    fn fixture(work: impl FnOnce(Fixture)) {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, handles) = AppCtx::for_tests();
            let page = Rc::new(FakeLangPage::default());
            let i18n = I18n::for_ctx(&ctx, page.clone(), Box::new(FlatCatalog::new()), versions());
            work(Fixture {
                i18n,
                page,
                handles,
                ctx,
            });
        });
        owner.cleanup();
    }

    fn versions() -> BTreeMap<String, String> {
        [("zh-CN", "v1"), ("zh-TW", "v2")]
            .into_iter()
            .map(|(lang, version)| (lang.to_owned(), version.to_owned()))
            .collect()
    }

    fn serve(fixture: &Fixture) {
        let http = &fixture.handles.http;
        http.answer(
            "/static/locales/en.json",
            200,
            r#"{"hello":"Hello","only":{"en":"English only"},"same":"same"}"#,
        );
        http.answer(
            "/static/locales/zh-CN.json?v=v1",
            200,
            r#"{"hello":"你好","same":"same"}"#,
        );
        http.answer(
            "/static/locales/zh-TW.json?v=v2",
            200,
            r#"{"hello":"你好嗎"}"#,
        );
    }

    #[test]
    fn the_catalog_finds_dotted_keys_and_nothing_else() {
        let mut catalog = FlatCatalog::new();
        catalog.register(
            Lang::En,
            json!({"a": {"b": "deep", "n": 1, "o": {}}, "top": "x", "list": ["zero", "one"]}),
        );
        assert_eq!(catalog.get(Lang::En, "a.b").as_deref(), Some("deep"));
        assert_eq!(catalog.get(Lang::En, "top").as_deref(), Some("x"));
        assert_eq!(
            catalog.get(Lang::En, "a.n"),
            None,
            "a number is not a string"
        );
        assert_eq!(
            catalog.get(Lang::En, "a.o"),
            None,
            "an object is not a string"
        );
        assert_eq!(
            catalog.get(Lang::En, "a.b.c"),
            None,
            "a path through a string"
        );
        assert_eq!(catalog.get(Lang::En, "a."), None);
        assert_eq!(catalog.get(Lang::En, ""), None);
        assert_eq!(catalog.get(Lang::En, "list.1").as_deref(), Some("one"));
        assert_eq!(
            catalog.get(Lang::En, "list.01"),
            None,
            "an index in canonical form only"
        );
        assert_eq!(
            catalog.get(Lang::ZhCn, "a.b"),
            None,
            "no table for this language"
        );
    }

    #[test]
    fn the_catalog_blocks_the_names_that_reach_the_prototype() {
        let mut catalog = FlatCatalog::new();
        catalog.register(
            Lang::En,
            json!({"__proto__": "p", "constructor": {"x": "c"}, "prototype": "q", "ok": "fine"}),
        );
        for key in ["__proto__", "constructor.x", "prototype", "a.__proto__"] {
            assert_eq!(catalog.get(Lang::En, key), None, "{key}");
        }
        assert_eq!(catalog.get(Lang::En, "ok").as_deref(), Some("fine"));
    }

    #[test]
    fn registering_again_replaces_the_table_and_keeps_its_place() {
        let mut catalog = FlatCatalog::new();
        catalog.register(Lang::ZhCn, json!({"a": "1"}));
        catalog.register(Lang::En, json!({"a": "2"}));
        catalog.register(Lang::ZhCn, json!({"a": "3"}));
        assert_eq!(catalog.langs(), [Lang::ZhCn, Lang::En]);
        assert_eq!(catalog.get(Lang::ZhCn, "a").as_deref(), Some("3"));
    }

    #[test]
    fn register_locale_ignores_an_empty_name_and_data_that_is_not_a_table() {
        fixture(|f| {
            f.i18n.register_locale("", json!({"a": "x"}));
            f.i18n.register_locale("en", json!("text"));
            f.i18n.register_locale("en", json!(null));
            f.i18n.register_locale("en", json!(5));
            assert!(f.i18n.available().is_empty());
            f.i18n.register_locale(" ZH-hk ", json!({"a": "x"}));
            f.i18n.register_locale("en", json!([]));
            assert_eq!(f.i18n.available(), [Lang::ZhTw, Lang::En]);
        });
    }

    #[test]
    fn set_lang_writes_the_signal_the_page_and_the_offline_key() {
        fixture(|f| {
            assert_eq!(f.i18n.set_lang("zh-HK"), Lang::ZhTw);
            assert_eq!(f.ctx.lang.get_untracked(), Lang::ZhTw);
            assert_eq!(f.i18n.lang(), Lang::ZhTw);
            assert_eq!(
                *f.page.html.borrow(),
                ("zh-TW".to_owned(), "ltr".to_owned())
            );
            assert_eq!(
                f.handles.local.get(PAGE_LANGUAGE_KEY).as_deref(),
                Some("zh-TW")
            );
            assert_eq!(f.i18n.set_lang("fr"), Lang::En);
            assert_eq!(
                f.handles.local.get(PAGE_LANGUAGE_KEY).as_deref(),
                Some("en")
            );
        });
    }

    #[test]
    fn t_falls_back_to_english_then_to_the_key() {
        fixture(|f| {
            f.i18n.register_locale("en", json!({"a": "A", "b": "B"}));
            f.i18n.register_locale("zh-CN", json!({"a": "甲"}));
            f.i18n.set_lang("zh-CN");
            assert_eq!(f.i18n.t("a"), "甲");
            assert_eq!(f.i18n.t("b"), "B", "missing in zh-CN, found in English");
            assert_eq!(f.i18n.t("c"), "c", "missing everywhere gives the key");
            f.i18n.set_lang("zh-TW");
            assert_eq!(f.i18n.t("a"), "A", "no zh-TW table reads the English one");
            assert_eq!(
                f.handles.spawner.pending(),
                0,
                "nothing to fetch without a base url"
            );
        });
    }

    #[test]
    fn a_missing_english_table_is_fetched_once_and_the_page_is_translated_after() {
        fixture(|f| {
            serve(&f);
            let node = FakeNode::with_attrs(&[("data-i18n", "hello")], "Hello (static)");
            f.page.nodes.borrow_mut().push(Rc::clone(&node));
            *f.i18n.inner.base_url.borrow_mut() = Some(LOCALE_BASE_URL.to_owned());
            f.i18n.set_lang("zh-CN");

            assert_eq!(f.i18n.t("hello"), "hello", "nothing is registered yet");
            assert_eq!(f.i18n.t("hello"), "hello");
            f.handles.settle();
            assert_eq!(f.handles.http.count("/static/locales/en.json"), 1);
            assert_eq!(f.i18n.t("hello"), "Hello");
            assert_eq!(
                *node.text.borrow(),
                "Hello",
                "translated after the English table came"
            );
        });
    }

    #[test]
    fn load_locale_dedupes_and_reports_failures_as_false() {
        fixture(|f| {
            serve(&f);
            f.handles
                .http
                .answer("/static/locales/zh-TW.json?v=v2", 404, "no");
            *f.i18n.inner.base_url.borrow_mut() = Some(LOCALE_BASE_URL.to_owned());
            let log = Rc::new(RefCell::new(Vec::<(&str, bool)>::new()));
            for name in ["first", "second"] {
                let load = f.i18n.load_locale(Lang::ZhCn);
                let log = Rc::clone(&log);
                f.ctx.spawner().spawn(Box::pin(async move {
                    let ok = load.await;
                    log.borrow_mut().push((name, ok));
                }));
            }
            let missing = f.i18n.load_locale(Lang::ZhTw);
            let sink = Rc::clone(&log);
            f.ctx.spawner().spawn(Box::pin(async move {
                let ok = missing.await;
                sink.borrow_mut().push(("missing", ok));
            }));
            f.handles.settle();
            assert_eq!(f.handles.http.count("/static/locales/zh-CN.json?v=v1"), 1);
            assert_eq!(
                *log.borrow(),
                [("first", true), ("second", true), ("missing", false)]
            );
            assert_eq!(f.i18n.available(), [Lang::ZhCn]);
        });
    }

    #[test]
    fn a_load_without_a_base_url_gives_false_and_sends_nothing() {
        fixture(|f| {
            let load = f.i18n.load_locale(Lang::ZhCn);
            let seen = Rc::new(Cell::new(None));
            let sink = Rc::clone(&seen);
            f.ctx.spawner().spawn(Box::pin(async move {
                sink.set(Some(load.await));
            }));
            f.handles.settle();
            assert_eq!(seen.get(), Some(false));
            assert!(f.handles.http.requests().is_empty());
        });
    }

    #[test]
    fn a_null_file_counts_as_loaded_but_registers_nothing() {
        fixture(|f| {
            f.handles
                .http
                .answer("/static/locales/en.json", 200, "null");
            *f.i18n.inner.base_url.borrow_mut() = Some(LOCALE_BASE_URL.to_owned());
            let load = f.i18n.load_locale(Lang::En);
            let seen = Rc::new(Cell::new(None));
            let sink = Rc::clone(&seen);
            f.ctx.spawner().spawn(Box::pin(async move {
                sink.set(Some(load.await));
            }));
            f.handles.settle();
            assert_eq!(seen.get(), Some(true));
            assert!(f.i18n.available().is_empty());
        });
    }

    #[test]
    fn a_failed_english_load_is_not_tried_again() {
        fixture(|f| {
            f.handles.http.answer("/static/locales/en.json", 500, "no");
            *f.i18n.inner.base_url.borrow_mut() = Some(LOCALE_BASE_URL.to_owned());
            f.i18n.set_lang("zh-CN");
            f.i18n.t("x");
            f.handles.settle();
            f.i18n.t("y");
            f.handles.settle();
            assert_eq!(f.handles.http.count("/static/locales/en.json"), 1);
        });
    }

    #[test]
    fn a_missing_key_on_an_english_page_without_a_table_fetches_nothing() {
        fixture(|f| {
            serve(&f);
            *f.i18n.inner.base_url.borrow_mut() = Some(LOCALE_BASE_URL.to_owned());
            assert_eq!(f.i18n.lang(), Lang::En);
            assert_eq!(f.i18n.t("hello"), "hello");
            f.handles.settle();
            assert!(
                f.handles.http.requests().is_empty(),
                "the script asks for English only while another language is on screen"
            );
        });
    }

    #[test]
    fn init_loads_the_language_sets_it_and_translates() {
        fixture(|f| {
            serve(&f);
            let node = FakeNode::with_attrs(&[("data-i18n", "hello")], "static");
            f.page.nodes.borrow_mut().push(Rc::clone(&node));
            let i18n = f.i18n.clone();
            f.ctx.spawner().spawn(Box::pin(async move {
                i18n.init(InitOptions {
                    lang: Some("zh-CN".into()),
                    locale_base_url: Some(LOCALE_BASE_URL.into()),
                    translate_dom: true,
                })
                .await;
            }));
            f.handles.settle();
            assert_eq!(f.i18n.lang(), Lang::ZhCn);
            assert_eq!(*node.text.borrow(), "你好");
            assert_eq!(
                f.handles.http.count("/static/locales/en.json"),
                1,
                "English follows"
            );
            assert_eq!(f.i18n.available(), [Lang::ZhCn, Lang::En]);
        });
    }

    #[test]
    fn init_without_a_language_detects_it() {
        fixture(|f| {
            serve(&f);
            *f.page.navigator.borrow_mut() = Some("zh-HK".into());
            let i18n = f.i18n.clone();
            f.ctx.spawner().spawn(Box::pin(async move {
                i18n.init(InitOptions {
                    lang: Some(String::new()),
                    locale_base_url: Some(LOCALE_BASE_URL.into()),
                    translate_dom: true,
                })
                .await;
            }));
            f.handles.settle();
            assert_eq!(f.i18n.lang(), Lang::ZhTw);
            assert_eq!(f.handles.http.count("/static/locales/zh-TW.json?v=v2"), 1);
        });
    }

    #[test]
    fn detect_reads_the_query_then_the_stored_value_then_the_global_then_the_browser() {
        fixture(|f| {
            *f.page.navigator.borrow_mut() = Some("zh-CN".into());
            assert_eq!(f.i18n.detect(), Lang::ZhCn);
            *f.page.global.borrow_mut() = Some("pseudo".into());
            assert_eq!(f.i18n.detect(), Lang::Pseudo);
            f.handles.local.set(DETECT_KEY, "zh-TW");
            assert_eq!(f.i18n.detect(), Lang::ZhTw);
            *f.page.query.borrow_mut() = Some("en".into());
            assert_eq!(f.i18n.detect(), Lang::En);
        });
    }

    #[test]
    fn a_page_that_is_already_translated_is_not_fetched_again_by_init() {
        fixture(|f| {
            serve(&f);
            f.i18n.register_locale("zh-CN", json!({"hello": "inline"}));
            f.i18n.register_locale("en", json!({"hello": "inline en"}));
            let i18n = f.i18n.clone();
            f.ctx.spawner().spawn(Box::pin(async move {
                i18n.init(InitOptions {
                    lang: Some("zh-CN".into()),
                    locale_base_url: Some(LOCALE_BASE_URL.into()),
                    translate_dom: true,
                })
                .await;
            }));
            f.handles.settle();
            assert!(f.handles.http.requests().is_empty());
            assert_eq!(f.i18n.t("hello"), "inline");
        });
    }

    fn switcher(f: &Fixture, value: &str) -> Rc<Cell<Option<SwitchOutcome>>> {
        let outcome = Rc::new(Cell::new(None));
        let sink = Rc::clone(&outcome);
        let i18n = f.i18n.clone();
        let value = value.to_owned();
        f.ctx.spawner().spawn(Box::pin(async move {
            sink.set(Some(i18n.switch(&value).await));
        }));
        outcome
    }

    #[test]
    fn a_switch_loads_the_target_and_english_then_sets_translates_and_announces() {
        fixture(|f| {
            serve(&f);
            *f.i18n.inner.base_url.borrow_mut() = Some(LOCALE_BASE_URL.to_owned());
            let node = FakeNode::with_attrs(&[("data-i18n", "hello")], "static");
            f.page.nodes.borrow_mut().push(Rc::clone(&node));
            let saved = Rc::new(RefCell::new(Vec::<SwitchEvent>::new()));
            let sink = Rc::clone(&saved);
            f.i18n
                .after_switch(move |event| sink.borrow_mut().push(event.clone()));

            let outcome = switcher(&f, "zh-TW");
            f.handles.settle();
            assert_eq!(outcome.get(), Some(SwitchOutcome::Applied(Lang::ZhTw)));
            assert_eq!(f.i18n.lang(), Lang::ZhTw);
            assert_eq!(*node.text.borrow(), "你好嗎");
            assert_eq!(*f.page.announced.borrow(), [Lang::ZhTw]);
            assert_eq!(f.i18n.available(), [Lang::ZhTw, Lang::En]);
            assert_eq!(
                *saved.borrow(),
                [SwitchEvent {
                    value: "zh-TW".into(),
                    lang: Lang::ZhTw
                }]
            );
        });
    }

    #[test]
    fn a_switch_to_english_needs_no_second_file() {
        fixture(|f| {
            serve(&f);
            *f.i18n.inner.base_url.borrow_mut() = Some(LOCALE_BASE_URL.to_owned());
            let outcome = switcher(&f, "en");
            f.handles.settle();
            assert_eq!(outcome.get(), Some(SwitchOutcome::Applied(Lang::En)));
            assert_eq!(f.handles.http.count("/static/locales/en.json"), 1);
            assert_eq!(f.handles.http.requests().len(), 1);
        });
    }

    #[test]
    fn auto_switches_to_the_detected_language() {
        fixture(|f| {
            serve(&f);
            *f.i18n.inner.base_url.borrow_mut() = Some(LOCALE_BASE_URL.to_owned());
            *f.page.navigator.borrow_mut() = Some("zh-CN".into());
            let outcome = switcher(&f, "auto");
            f.handles.settle();
            assert_eq!(outcome.get(), Some(SwitchOutcome::Applied(Lang::ZhCn)));
        });
    }

    #[test]
    fn a_newer_switch_overtakes_an_older_one_that_waits_for_its_file() {
        fixture(|f| {
            serve(&f);
            *f.i18n.inner.base_url.borrow_mut() = Some(LOCALE_BASE_URL.to_owned());
            f.i18n.register_locale("en", json!({"hello": "Hello"}));
            f.handles.http.hold("/static/locales/zh-CN.json?v=v1");
            let saved = Rc::new(RefCell::new(Vec::<String>::new()));
            let sink = Rc::clone(&saved);
            f.i18n
                .after_switch(move |event| sink.borrow_mut().push(event.value.clone()));

            let older = switcher(&f, "zh-CN");
            f.handles.settle();
            assert_eq!(older.get(), None, "waits for the held file");
            let newer = switcher(&f, "zh-TW");
            f.handles.settle();
            assert_eq!(newer.get(), Some(SwitchOutcome::Applied(Lang::ZhTw)));
            assert_eq!(older.get(), None);

            f.handles.http.release("/static/locales/zh-CN.json?v=v1");
            f.handles.settle();
            assert_eq!(older.get(), Some(SwitchOutcome::Superseded));
            assert_eq!(f.i18n.lang(), Lang::ZhTw, "the older switch did not win");
            assert_eq!(
                *saved.borrow(),
                ["zh-TW"],
                "only the newest becomes the preference"
            );
            assert_eq!(*f.page.announced.borrow(), [Lang::ZhTw]);
        });
    }

    #[test]
    fn a_listener_that_starts_a_switch_during_the_announcement_supersedes_the_one_that_sent_it() {
        fixture(|f| {
            serve(&f);
            *f.i18n.inner.base_url.borrow_mut() = Some(LOCALE_BASE_URL.to_owned());
            let again = f.i18n.clone();
            let fired = Rc::new(Cell::new(false));
            let flag = Rc::clone(&fired);
            *f.page.on_announce.borrow_mut() = Some(Box::new(move |_| {
                if !flag.replace(true) {
                    again.switch_in_background("zh-TW".to_owned());
                }
            }));
            let saved = Rc::new(RefCell::new(Vec::<String>::new()));
            let sink = Rc::clone(&saved);
            f.i18n
                .after_switch(move |event| sink.borrow_mut().push(event.value.clone()));

            let first = switcher(&f, "zh-CN");
            f.handles.settle();
            assert_eq!(first.get(), Some(SwitchOutcome::Superseded));
            assert_eq!(f.i18n.lang(), Lang::ZhTw);
            assert_eq!(*saved.borrow(), ["zh-TW"]);
        });
    }

    #[test]
    fn a_failed_load_still_applies_the_switch_with_what_the_page_has() {
        fixture(|f| {
            *f.i18n.inner.base_url.borrow_mut() = Some(LOCALE_BASE_URL.to_owned());
            f.i18n.register_locale("en", json!({"hello": "Hello"}));
            let node = FakeNode::with_attrs(&[("data-i18n", "hello")], "static");
            f.page.nodes.borrow_mut().push(Rc::clone(&node));
            let outcome = switcher(&f, "zh-CN");
            f.handles.settle();
            assert_eq!(outcome.get(), Some(SwitchOutcome::Applied(Lang::ZhCn)));
            assert_eq!(f.i18n.lang(), Lang::ZhCn);
            assert_eq!(*node.text.borrow(), "Hello", "the English table answers");
        });
    }

    #[test]
    fn the_translation_pass_writes_text_html_and_attributes_and_skips_misses() {
        fixture(|f| {
            f.i18n.register_locale(
                "en",
                json!({
                    "t": "Text", "h": "<b>Bold</b>", "ti": "Title", "ph": "Place", "al": "Alt",
                    "ar": "Aria", "va": "Value", "same": "same", "obj": {"x": "y"},
                }),
            );
            let all = FakeNode::with_attrs(
                &[
                    ("data-i18n", "t"),
                    ("data-i18n-html", "h"),
                    ("data-i18n-title", "ti"),
                    ("data-i18n-placeholder", "ph"),
                    ("data-i18n-alt", "al"),
                    ("data-i18n-aria-label", "ar"),
                    ("data-i18n-value", "va"),
                ],
                "old",
            );
            let misses = FakeNode::with_attrs(
                &[
                    ("data-i18n", "nope"),
                    ("data-i18n-title", ""),
                    ("data-i18n-alt", "obj"),
                    ("data-i18n-value", "same"),
                ],
                "keep",
            );
            f.page.nodes.borrow_mut().push(Rc::clone(&all));
            f.page.nodes.borrow_mut().push(Rc::clone(&misses));
            f.i18n.set_lang("en");
            f.i18n.translate_dom();

            assert_eq!(*all.text.borrow(), "Text");
            assert_eq!(*all.html.borrow(), "<b>Bold</b>");
            let props = all.props.borrow();
            assert_eq!(props.get("title").map(String::as_str), Some("Title"));
            assert_eq!(props.get("placeholder").map(String::as_str), Some("Place"));
            assert_eq!(props.get("alt").map(String::as_str), Some("Alt"));
            assert_eq!(props.get("value").map(String::as_str), Some("Value"));
            assert_eq!(
                all.written_attrs
                    .borrow()
                    .get("aria-label")
                    .map(String::as_str),
                Some("Aria"),
                "aria-label is an attribute, the rest are properties"
            );
            assert_eq!(*misses.text.borrow(), "keep");
            assert!(misses.props.borrow().is_empty());
            assert_eq!(
                misses.props.borrow().get("value"),
                None,
                "a translation equal to its key is not written"
            );
        });
    }
}
