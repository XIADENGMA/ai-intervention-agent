//! The browser side of `code-highlight.js`: the script of a component, the grammar table of Prism
//! and the two hooks that start the loads.
//!
//! `prism.min.js` stays on the page, with the grammars it carries. When a block names a language
//! that Prism has no grammar for, the hook asks the [`Loader`] for the component. The rules and the
//! order of the loads are in [`crate::description::loader`] and run on the host. This file only
//! touches the browser.

use std::rc::{Rc, Weak};

use aiia_ui_core::prism::MAX_CODE_CHARS;
use aiia_ui_web::WebError;
use aiia_ui_web::dom;
use aiia_ui_web::events::Listener;
use js_sys::{Function, JsString, Object, Reflect};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Element, Event, UrlSearchParams, console};

use super::js;
use crate::description::latch::Latch;
use crate::description::loader::{Loader, PrismEnv};
use crate::seams::LocalFuture;

/// What the page knows about the script of Prism that it did not write itself.
pub struct PrismScript {
    /// The `v` of the address of `prism.min.js`. The old page carried it on the tag of
    /// `code-highlight.js` as `data-version`, and the server writes the same value in both.
    pub version: String,
    /// The CSP nonce of that tag. The script of a component is a script of the page, so it carries
    /// the same nonce.
    pub nonce: String,
}

impl PrismScript {
    /// Read the tag of `prism.min.js`. A page without the tag has no version and no nonce.
    pub fn find() -> Self {
        let tag = dom::query::<Element>("script[src*=\"prism.min.js\"]");
        let version = tag
            .as_ref()
            .and_then(|tag| dom::attr(tag, "src"))
            .and_then(|src| {
                let query = src.split_once('?')?.1;
                UrlSearchParams::new_with_str(query).ok()?.get("v")
            })
            .unwrap_or_default();
        let nonce = tag
            .as_ref()
            .and_then(|tag| js::get(tag, "nonce"))
            .and_then(|nonce| nonce.as_string())
            .unwrap_or_default();
        Self { version, nonce }
    }
}

/// `Prism.languages`, when Prism is there.
fn languages() -> Option<JsValue> {
    js::get(&js::global("Prism")?, "languages")
}

/// A `<script>` that was put into the head and has not finished. Dropping it takes the element
/// out of the head, which the old script did in `onload` and in `onerror`.
struct ScriptLoad {
    script: Element,
    done: Rc<Latch>,
    _load: Listener,
    _error: Listener,
}

impl ScriptLoad {
    fn start(url: &str, nonce: &str) -> Result<Self, WebError> {
        let script = dom::create("script")?;
        js::set(&script, "async", &JsValue::TRUE);
        dom::set_attr(&script, "src", url);
        if !nonce.is_empty() {
            js::set(&script, "nonce", &JsValue::from_str(nonce));
        }
        let done = Latch::new();
        let on_load = Rc::clone(&done);
        let load = Listener::add::<Event>(&script, "load", move |_| on_load.set(true))?;
        let on_error = Rc::clone(&done);
        let error = Listener::add::<Event>(&script, "error", move |_| on_error.set(false))?;
        let head = dom::query::<Element>("head")
            .ok_or_else(|| WebError::Js("the page has no head".to_owned()))?;
        head.append_child(&script)
            .map_err(|error| WebError::from_js(&error))?;
        Ok(Self {
            script,
            done,
            _load: load,
            _error: error,
        })
    }

    async fn finished(self) -> bool {
        let done = Rc::clone(&self.done);
        done.wait().await
    }
}

impl Drop for ScriptLoad {
    fn drop(&mut self) {
        self.script.remove();
    }
}

/// The browser that the [`Loader`] works against.
pub struct BrowserPrism {
    nonce: String,
}

impl BrowserPrism {
    pub fn new(nonce: &str) -> Self {
        Self {
            nonce: nonce.to_owned(),
        }
    }
}

impl PrismEnv for BrowserPrism {
    fn add_script(&self, url: &str) -> LocalFuture<bool> {
        let nonce = self.nonce.clone();
        let url = url.to_owned();
        Box::pin(async move {
            match ScriptLoad::start(&url, &nonce) {
                Ok(load) => load.finished().await,
                Err(error) => {
                    console::warn_1(&JsValue::from_str(&format!(
                        "Prism component script failed: {error}"
                    )));
                    false
                }
            }
        })
    }

    fn has_grammar(&self, name: &str) -> bool {
        languages()
            .and_then(|languages| js::get(&languages, name))
            .is_some_and(|grammar| grammar.is_truthy())
    }

    fn share_grammar(&self, name: &str, alias: &str) {
        let Some(languages) = languages() else {
            return;
        };
        if let Some(grammar) = js::get(&languages, name) {
            js::set(&languages, alias, &grammar);
        }
    }
}

/// `env.code.length`, in UTF-16 units as the script counts them. A block with no code counts 0.
fn code_len(env: &JsValue) -> usize {
    js::get(env, "code")
        .and_then(|code| code.dyn_into::<JsString>().ok())
        .map_or(0, |code| code.length() as usize)
}

/// The two hooks of the plugin, added to Prism and taken out again on drop.
pub struct PrismHooks {
    hooks: JsValue,
    plugins: Option<JsValue>,
    added: Vec<(&'static str, Function)>,
    _closures: [Closure<dyn FnMut(JsValue)>; 2],
}

impl PrismHooks {
    /// `Prism.hooks.add('before-highlight', ...)`, `Prism.hooks.add('complete', ...)` and
    /// `Prism.plugins.aiiaCodeHighlight = { maxChars }`. Gives `None` when this Prism has no
    /// hooks, as the old script returned at once.
    pub fn install(prism: &JsValue, loader: Weak<Loader>, env: Rc<BrowserPrism>) -> Option<Self> {
        let hooks = js::get(prism, "hooks")?;

        let before = Closure::<dyn FnMut(JsValue)>::new(move |block: JsValue| {
            if aiia_ui_core::prism::drops_grammar(code_len(&block)) {
                js::set(&block, "grammar", &JsValue::NULL);
            }
        });

        let prism_object = prism.clone();
        let complete = Closure::<dyn FnMut(JsValue)>::new(move |block: JsValue| {
            let Some(loader) = loader.upgrade() else {
                return;
            };
            let language = js::get(&block, "language")
                .and_then(|language| language.as_string())
                .unwrap_or_default();
            let has_grammar = js::get(&block, "grammar").is_some_and(|grammar| grammar.is_truthy());
            let Some(element) =
                js::get(&block, "element").and_then(|element| element.dyn_into::<Element>().ok())
            else {
                return;
            };
            let browser = Rc::clone(&env);
            let prism = prism_object.clone();
            let named = language.clone();
            loader.on_complete(
                &language,
                has_grammar,
                code_len(&block),
                Box::new(move |loaded| {
                    let connected = element.is_connected();
                    if aiia_ui_core::prism::should_rehighlight(
                        loaded,
                        browser.has_grammar(&named),
                        connected,
                    ) && let Err(error) = js::call(&prism, "highlightElement", &[&element])
                    {
                        console::debug_2(&JsValue::from_str("code highlight failed:"), &error);
                    }
                }),
            );
        });

        let mut added = Vec::new();
        for (name, closure) in [("before-highlight", &before), ("complete", &complete)] {
            let function: Function = closure.as_ref().unchecked_ref::<Function>().clone();
            if js::call(&hooks, "add", &[&JsValue::from_str(name), &function]).is_ok() {
                added.push((name, function));
            }
        }

        let plugins = js::get(prism, "plugins");
        if let Some(plugins) = &plugins {
            let marker = Object::new();
            let max = JsValue::from_f64(MAX_CODE_CHARS as f64);
            js::set(&marker, "maxChars", &max);
            js::set(plugins, "aiiaCodeHighlight", &marker);
        }
        Some(Self {
            hooks,
            plugins,
            added,
            _closures: [before, complete],
        })
    }

    /// How many hooks this has added. The browser test reads it.
    pub fn hook_count(&self) -> usize {
        self.added.len()
    }
}

impl Drop for PrismHooks {
    fn drop(&mut self) {
        if let Some(all) = js::get(&self.hooks, "all") {
            for (name, function) in &self.added {
                let Some(list) = js::get(&all, name) else {
                    continue;
                };
                let index = js::call(&list, "indexOf", &[function])
                    .ok()
                    .and_then(|index| index.as_f64())
                    .unwrap_or(-1.0);
                if index >= 0.0 {
                    let _ = js::call(
                        &list,
                        "splice",
                        &[&JsValue::from_f64(index), &JsValue::from_f64(1.0)],
                    );
                }
            }
        }
        if let Some(plugins) = &self.plugins {
            let _ = Reflect::delete_property(
                plugins.unchecked_ref::<Object>(),
                &"aiiaCodeHighlight".into(),
            );
        }
    }
}
