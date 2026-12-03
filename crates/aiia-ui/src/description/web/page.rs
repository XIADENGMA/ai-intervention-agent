//! The part of the page that paints a message and loads the details of a task.
//!
//! [`Describer`] owns what the paint leaves behind: the frames that wait, the copy buttons, the
//! listeners of the pictures, the listeners of the MathJax script and the hooks in Prism. The
//! flow in [`crate::description::flow`] decides what happens. This holds the browser state that
//! it works on, and hands the two seams (`Render` and `Details`) to the rest of the page.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use wasm_bindgen::JsValue;
use web_sys::{Element, console};

use super::copy::CopyButtons;
use super::js;
use super::math::MathLoader;
use super::prism::{BrowserPrism, PrismHooks, PrismScript};
use super::surface::WebSurface;
use super::zoom::Zoom;
use crate::app_ctx::AppCtx;
use crate::description::details::{DetailsLoader, DetailsPage};
use crate::description::flow::{self, Pending, Surface};
use crate::description::loader::Loader;
use crate::seams::Render;

/// The loader and the hooks that go with it. They exist once Prism does.
struct PrismState {
    _loader: Rc<Loader>,
    hooks: PrismHooks,
}

pub struct Describer {
    ctx: AppCtx,
    copy: CopyButtons,
    zoom: Zoom,
    math: MathLoader,
    prism: RefCell<Option<PrismState>>,
    frames: RefCell<Vec<Pending>>,
    this: Weak<Describer>,
}

thread_local! {
    /// The describer of the page that is running, for the exports of the browser test.
    static CURRENT: RefCell<Weak<Describer>> = const { RefCell::new(Weak::new()) };
}

/// The describer of the page that is running, if there is one.
pub fn current() -> Option<Rc<Describer>> {
    CURRENT.with(|current| current.borrow().upgrade())
}

impl Describer {
    fn new(ctx: AppCtx) -> Rc<Self> {
        Rc::new_cyclic(|this| Self {
            ctx,
            copy: CopyButtons::default(),
            zoom: Zoom::default(),
            math: MathLoader::default(),
            prism: RefCell::new(None),
            frames: RefCell::new(Vec::new()),
            this: this.clone(),
        })
    }

    pub fn ctx(&self) -> AppCtx {
        self.ctx
    }

    pub fn copy(&self) -> &CopyButtons {
        &self.copy
    }

    pub fn zoom(&self) -> &Zoom {
        &self.zoom
    }

    pub fn math(&self) -> &MathLoader {
        &self.math
    }

    /// Put the plugin into Prism, once Prism is there. `code-highlight.js` ran at the load of the
    /// page and did nothing when Prism was missing. The page may start before `prism.min.js` has
    /// run, so the paint asks again each time until the hooks are in.
    pub fn ensure_prism(&self) {
        if self.prism.borrow().is_some() {
            return;
        }
        let Some(prism) = js::global("Prism") else {
            return;
        };
        let script = PrismScript::find();
        let env = Rc::new(BrowserPrism::new(&script.nonce));
        let loader = Loader::new(env.clone(), self.ctx.spawner(), &script.version);
        let Some(hooks) = PrismHooks::install(&prism, loader.weak(), env) else {
            return;
        };
        *self.prism.borrow_mut() = Some(PrismState {
            _loader: loader,
            hooks,
        });
    }

    fn surface(&self, element: Element) -> Rc<dyn Surface> {
        Rc::new(WebSurface::new(self.this.clone(), element))
    }

    /// `renderMarkdownContent(target, text, true)`.
    pub fn markdown_into(&self, target: &Element, text: &str) {
        // A frame that has run is done with its token. It goes now, and not inside the frame.
        self.frames
            .borrow_mut()
            .retain(|pending| !pending.done.get());
        let surface = self.surface(target.clone());
        let scheduler = self.ctx.scheduler();
        if let Some(pending) = flow::markdown_into(&surface, scheduler.as_ref(), text) {
            self.frames.borrow_mut().push(pending);
        }
    }

    /// `updateDescriptionDisplay(prompt)`.
    pub fn show_prompt(&self, prompt: &str) {
        let element: Element = self.ctx.els().description.clone().into();
        flow::update_now(self.surface(element).as_ref(), prompt);
    }

    /// What the page holds on to, for the browser test: buttons, pictures, MathJax listeners, hooks
    /// in Prism and frames that wait.
    pub fn held(&self) -> [usize; 5] {
        [
            self.copy.len(),
            self.zoom.len(),
            self.math.len(),
            self.prism
                .borrow()
                .as_ref()
                .map_or(0, |state| state.hooks.hook_count()),
            self.frames
                .borrow()
                .iter()
                .filter(|pending| !pending.done.get())
                .count(),
        ]
    }
}

/// The `Render` seam.
struct WebRender {
    describer: Weak<Describer>,
}

impl Render for WebRender {
    fn markdown_into(&self, target: &Element, text: &str) {
        if let Some(describer) = self.describer.upgrade() {
            describer.markdown_into(target, text);
        }
    }

    fn show_prompt(&self, prompt: &str) {
        if let Some(describer) = self.describer.upgrade() {
            describer.show_prompt(prompt);
        }
    }
}

/// What `loadTaskDetails` needs besides the seams.
struct WebPage {
    describer: Weak<Describer>,
}

impl DetailsPage for WebPage {
    fn show_prompt(&self, prompt: &str) {
        if let Some(describer) = self.describer.upgrade() {
            describer.show_prompt(prompt);
        }
    }

    fn log_error(&self, what: &str, detail: &str) {
        console::error_2(&JsValue::from_str(what), &JsValue::from_str(detail));
    }

    fn log_debug(&self, message: &str) {
        js::debug_log(message);
    }
}

/// The `init` of slice S7: register the two seams and put the plugin into Prism.
pub fn init(ctx: &AppCtx) {
    let describer = Describer::new(*ctx);
    describer.ensure_prism();
    let weak = Rc::downgrade(&describer);
    CURRENT.with(|current| *current.borrow_mut() = weak.clone());
    ctx.update_seams(|seams| {
        seams.render = Rc::new(WebRender {
            describer: weak.clone(),
        });
        seams.details = Rc::new(DetailsLoader::new(
            *ctx,
            Rc::new(WebPage { describer: weak }),
        ));
    });
    ctx.keep(describer);
}
