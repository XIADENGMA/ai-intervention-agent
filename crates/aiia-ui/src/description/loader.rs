//! The loader of Prism grammars: the `load` of `code-highlight.js`.
//!
//! A code block whose language has no grammar in `prism.min.js` asks for the script of its
//! component. The script loads once, whatever the number of blocks that ask, and a failed load is
//! remembered too, so a block of that language never asks again. A component that extends another
//! waits for it. The browser side, which adds the `<script>` element and reads the grammar table of
//! Prism, is behind [`PrismEnv`], so the order of the loads runs on the host.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use aiia_ui_core::prism::{self, Component};
use aiia_ui_web::spawn::{LocalTask, Spawner};

use super::latch::Latch;
use crate::seams::LocalFuture;

/// What the loader needs from the browser.
pub trait PrismEnv {
    /// `addScript`: put the script into the head, and say whether it loaded (`true`) or failed
    /// (`false`). The script element goes again when the browser has finished with it.
    fn add_script(&self, url: &str) -> LocalFuture<bool>;
    /// `Boolean(Prism.languages[name])`.
    fn has_grammar(&self, name: &str) -> bool;
    /// `Prism.languages[alias] = Prism.languages[name]`.
    fn share_grammar(&self, name: &str, alias: &str);
}

/// The loads that have started, by component.
pub struct Loader {
    env: Rc<dyn PrismEnv>,
    spawner: Rc<dyn Spawner>,
    version: String,
    loads: RefCell<HashMap<&'static str, Rc<Latch>>>,
    this: Weak<Loader>,
}

impl Loader {
    /// `version` is the query of the script addresses: the version of `prism.min.js`, which
    /// the page carries in the address of that script.
    pub fn new(env: Rc<dyn PrismEnv>, spawner: Rc<dyn Spawner>, version: &str) -> Rc<Self> {
        Rc::new_cyclic(|this| Self {
            env,
            spawner,
            version: version.to_owned(),
            loads: RefCell::default(),
            this: this.clone(),
        })
    }

    /// `load(name)`: the load of a component, which starts now unless it started before. The
    /// latch gives `true` when the grammar is there and `false` when the script or one of the
    /// components it needs failed or did not bring the grammar.
    pub fn load(&self, component: &'static Component) -> Rc<Latch> {
        if let Some(latch) = self.loads.borrow().get(component.name) {
            return Rc::clone(latch);
        }
        let latch = Latch::new();
        self.loads
            .borrow_mut()
            .insert(component.name, Rc::clone(&latch));
        // `Promise.all(requires.map(load))`: every requirement starts before any is waited for.
        let required: Vec<Rc<Latch>> = component
            .requires
            .iter()
            .filter_map(|name| prism::component_named(name))
            .map(|needed| self.load(needed))
            .collect();
        let url = prism::script_url(component.name, &self.version);
        let env = Rc::clone(&self.env);
        let result = Rc::clone(&latch);
        let spawner = Rc::clone(&self.spawner);
        self.spawner.spawn(Box::pin(async move {
            let waited_for_others = !required.is_empty();
            let mut all_loaded = true;
            for wait in required {
                all_loaded &= wait.wait().await;
            }
            let rest: LocalTask = Box::pin(async move {
                let loaded = all_loaded && env.add_script(&url).await;
                let ready = loaded && env.has_grammar(component.name);
                if ready {
                    for alias in component.aliases {
                        env.share_grammar(component.name, alias);
                    }
                }
                result.set(ready);
            });
            // The old script chains `Promise.all(...)` and then `.then(...)`. When the requirements
            // were pending, the `then` runs one turn after they settle, so a block that waited on
            // the same component directly acts first. A fresh task is that turn.
            if waited_for_others {
                spawner.spawn(rest);
            } else {
                rest.await;
            }
        }));
        latch
    }

    /// Run `then` with the outcome of a component's load, once it is known.
    pub fn after_load(&self, component: &'static Component, then: Box<dyn FnOnce(bool)>) {
        let latch = self.load(component);
        self.spawner
            .spawn(Box::pin(async move { then(latch.wait().await) }));
    }

    /// The `complete` hook: Prism has finished a block. When the block needs a component, load
    /// it, and call `then` with the outcome.
    pub fn on_complete(
        &self,
        language: &str,
        has_grammar: bool,
        code_len: usize,
        then: Box<dyn FnOnce(bool)>,
    ) {
        if let Some(component) = prism::wants_component(language, has_grammar, code_len) {
            self.after_load(component, then);
        }
    }

    /// How many components have started to load.
    pub fn started(&self) -> usize {
        self.loads.borrow().len()
    }

    /// A handle that does not keep the loader alive, for a callback that the browser holds.
    pub fn weak(&self) -> Weak<Loader> {
        self.this.clone()
    }
}

/// A browser that runs on the host: the scripts wait until a test finishes them.
pub mod doubles {
    use std::cell::RefCell;
    use std::collections::HashSet;
    use std::rc::Rc;

    use super::super::latch::Latch;
    use super::PrismEnv;
    use crate::seams::LocalFuture;

    /// Records what the loader did, in order, as the recorder of the old script wrote it.
    #[derive(Default)]
    pub struct FakePrism {
        pub trace: RefCell<Vec<String>>,
        grammars: RefCell<HashSet<String>>,
        waiting: RefCell<Vec<(String, Rc<Latch>)>>,
    }

    impl FakePrism {
        /// The scripts that were added and not finished yet.
        pub fn waiting(&self) -> Vec<String> {
            self.waiting
                .borrow()
                .iter()
                .map(|(url, _)| url.clone())
                .collect()
        }

        /// Prism has this grammar from now on.
        pub fn define(&self, name: &str) {
            self.grammars.borrow_mut().insert(name.to_owned());
        }

        /// Finish the script of a component: `loaded` is the `load` event, otherwise `error`.
        /// `defines` says whether the script brings the grammar. Gives `false` when no script of
        /// that component waits.
        pub fn finish(&self, name: &str, loaded: bool, defines: bool) -> bool {
            let prefix = format!("/static/js/prism-components/prism-{name}.min.js");
            let index = self
                .waiting
                .borrow()
                .iter()
                .position(|(url, _)| url.starts_with(&prefix));
            let Some(index) = index else {
                return false;
            };
            let (_, latch) = self.waiting.borrow_mut().remove(index);
            if loaded && defines {
                self.define(name);
            }
            latch.set(loaded);
            true
        }
    }

    impl PrismEnv for FakePrism {
        fn add_script(&self, url: &str) -> LocalFuture<bool> {
            self.trace.borrow_mut().push(format!("script {url}"));
            let latch = Latch::new();
            self.waiting
                .borrow_mut()
                .push((url.to_owned(), Rc::clone(&latch)));
            Box::pin(async move { latch.wait().await })
        }

        fn has_grammar(&self, name: &str) -> bool {
            self.grammars.borrow().contains(name)
        }

        fn share_grammar(&self, name: &str, alias: &str) {
            self.trace
                .borrow_mut()
                .push(format!("share {name} {alias}"));
            self.define(alias);
        }
    }
}
