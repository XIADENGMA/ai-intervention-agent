//! The strip of tiles and the object URLs behind it: `renderImagePreview`, `updateImageCounter`,
//! `updateImagePreviewVisibility` and the registry of `createObjectURL` in `image-upload.js`.
//!
//! The rules call the page through two traits. [`Strip`] is the list host: it draws a tile on the
//! next frame, takes it away, writes the counter and shows or hides the strip. [`UrlOps`] is the
//! host of the registry of object URLs.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use aiia_ui_core::image_rules::{
    Click, Entry, Node, Open, Source, UrlHost, failure_reason, open_arguments, tile,
};
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::WebError;
use aiia_ui_web::dom;
use aiia_ui_web::events::Listener;
use aiia_ui_web::visibility;
use leptos::prelude::WithValue;
use web_sys::{Element, Event, File, HtmlImageElement, Url};

use super::words::args_of;
use super::{ImagePage, PreviewLoad};

/// The list host. `file` is the picture that was picked, for the reason that a failure keeps.
pub(super) struct Strip<'a> {
    page: &'a ImagePage,
    file: Option<File>,
}

impl ImagePage {
    pub(super) fn strip(&self, file: Option<File>) -> Strip<'_> {
        Strip { page: self, file }
    }

    pub(super) fn urls(&self) -> UrlOps<'_> {
        UrlOps { page: self }
    }

    /// `renderImagePreview`: the tile is drawn on the next frame, when the picture is still in the
    /// list.
    fn schedule_draw(&self, entry: Entry<File>, loading: bool) {
        let weak = self.me.clone();
        let scheduler = self.ctx.scheduler();
        self.pool.once(
            move |task| scheduler.next_frame(task),
            move || {
                if let Some(page) = ImagePage::live(&weak) {
                    page.draw(&entry, loading);
                }
            },
        );
    }

    fn preview_element(id: &str) -> Option<Element> {
        dom::by_id::<Element>(&format!("preview-{id}"))
    }

    fn draw(&self, entry: &Entry<File>, loading: bool) {
        self.graveyard.borrow_mut().clear();
        self.previews.borrow_mut().retain(|load| !load.done.get());
        if !self.composer.borrow().is_active(entry) {
            return;
        }
        let id = entry.get().id.clone();
        let element = match Self::preview_element(&id) {
            Some(element) => element,
            None => {
                let Ok(created) = dom::create("div") else {
                    return;
                };
                created.set_id(&format!("preview-{id}"));
                created.set_class_name("image-preview-item");
                if self.els().image_previews.append_child(&created).is_err() {
                    return;
                }
                created
            }
        };
        self.fill(&element, entry, loading);

        let url = entry.get().preview_url.clone();
        let Some(url) = url.filter(|_| !loading) else {
            return;
        };
        // The old script loads the picture once more in an image of its own, and draws the tile
        // again when it has loaded. The tile shows the same picture, but its elements are new.
        let Ok(image) = HtmlImageElement::new() else {
            return;
        };
        let done = Rc::new(Cell::new(false));
        let flag = Rc::clone(&done);
        let weak = self.me.clone();
        let again = entry.clone();
        let listener = Listener::add(image.as_ref(), "load", move |_: Event| {
            if flag.replace(true) {
                return;
            }
            if let Some(page) = ImagePage::live(&weak) {
                page.schedule_redraw(again.clone());
            }
        });
        let Ok(listener) = listener else {
            return;
        };
        image.set_src(&url);
        self.previews.borrow_mut().push(PreviewLoad {
            done,
            _listener: listener,
            _image: image,
        });
    }

    fn schedule_redraw(&self, entry: Entry<File>) {
        let weak = self.me.clone();
        let scheduler = self.ctx.scheduler();
        self.pool.once(
            move |task| scheduler.next_frame(task),
            move || {
                let Some(page) = ImagePage::live(&weak) else {
                    return;
                };
                if !page.composer.borrow().is_active(&entry) {
                    return;
                }
                let id = entry.get().id.clone();
                if let Some(current) = Self::preview_element(&id) {
                    page.fill(&current, &entry, false);
                }
            },
        );
    }

    /// Replace the children of a tile with those of a freshly built one, as
    /// `replacePreviewChildren` does.
    fn fill(&self, element: &Element, entry: &Entry<File>, loading: bool) {
        let item = entry.snapshot();
        let words = self.words();
        let root = tile(&item, loading, &words);
        let mut listeners = Vec::new();
        let mut children = Vec::new();
        for child in &root.children {
            match self.build(child, entry) {
                Ok((built, mut hooks)) => {
                    children.push(built);
                    listeners.append(&mut hooks);
                }
                Err(error) => {
                    web_sys::console::warn_1(&format!("[aiia] tile not built: {error}").into());
                    return;
                }
            }
        }
        dom::clear(element);
        for child in &children {
            if let Err(error) = element.append_child(child) {
                super::warn("append tile", &error);
            }
        }
        let old = self
            .tiles
            .borrow_mut()
            .insert(item.id.clone(), listeners)
            .unwrap_or_default();
        self.graveyard.borrow_mut().extend(old);
    }

    /// One node of a tile as an element, with the listener of its click.
    fn build(
        &self,
        node: &Node,
        entry: &Entry<File>,
    ) -> Result<(Element, Vec<Listener>), WebError> {
        let element = dom::create(node.tag)?;
        // The attributes go in the order of the old script, which the serialized page shows.
        if node.tag == "img" {
            if let Some(src) = &node.src {
                dom::set_attr(&element, "src", src);
            }
            if let Some(alt) = &node.alt {
                dom::set_attr(&element, "alt", alt);
            }
            if let Some(class) = node.class {
                element.set_class_name(class);
            }
        } else {
            if let Some(class) = node.class {
                element.set_class_name(class);
            }
            if let Some(id) = &node.id {
                element.set_id(id);
            }
            if let Some(text) = &node.text {
                dom::set_text(&element, text);
            }
            for (name, value) in &node.attrs {
                dom::set_attr(&element, name, value);
            }
        }
        let mut listeners = Vec::new();
        for child in &node.children {
            let (built, mut hooks) = self.build(child, entry)?;
            element
                .append_child(&built)
                .map_err(|error| WebError::from_js(&error))?;
            listeners.append(&mut hooks);
        }
        if let Some(click) = node.click {
            listeners.push(self.on_click(&element, click, entry)?);
        }
        Ok((element, listeners))
    }

    fn on_click(
        &self,
        element: &Element,
        click: Click,
        entry: &Entry<File>,
    ) -> Result<Listener, WebError> {
        let weak = self.me.clone();
        let entry = entry.clone();
        Listener::add(element.as_ref(), "click", move |_: Event| {
            let Some(page) = ImagePage::live(&weak) else {
                return;
            };
            match click {
                Click::Open => {
                    let args = open_arguments(&entry.get());
                    page.open_modal(Open {
                        src: &args.src,
                        name: &args.name,
                        size: Some(args.size),
                        source: Source::Attached,
                    });
                }
                Click::Remove => {
                    let id = entry.get().id.clone();
                    page.remove_image(&id);
                }
            }
        })
    }

    /// `createObjectURL(file)`: the URL, which the registry now tracks. A refusal of the browser
    /// is logged and gives `None`.
    pub(super) fn create_object_url(&self, file: &File) -> Option<String> {
        match Url::create_object_url_with_blob(file) {
            Ok(url) => {
                self.registry
                    .borrow_mut()
                    .track(&url, self.now(), &mut self.urls());
                Some(url)
            }
            Err(error) => {
                super::warn("createObjectURL", &error);
                None
            }
        }
    }

    pub(super) fn revoke_object_url(&self, url: &str) {
        self.registry.borrow_mut().revoke(url, &mut self.urls());
    }

    /// `_reportImageFailure(file, message, reason)`: remember why the file was not added, and say
    /// so. The summary of the upload repeats the reason.
    pub(super) fn report(&self, file: Option<&File>, message: &str, reason: Option<&str>) {
        if let Some(file) = file {
            self.remember_reason(file, &failure_reason(message, reason));
        }
        self.say(message, StatusKind::Error);
    }

    fn weak_map(&self) -> js_sys::WeakMap {
        self.reasons
            .borrow_mut()
            .get_or_insert_with(js_sys::WeakMap::new)
            .clone()
    }

    fn remember_reason(&self, file: &File, reason: &str) {
        let object: &js_sys::Object = file.as_ref();
        self.weak_map().set(object, &reason.into());
    }

    /// `_failureReasonByFile.get(file)`.
    pub(super) fn reason_of(&self, file: &File) -> Option<String> {
        let object: &js_sys::Object = file.as_ref();
        self.weak_map().get(object).as_string()
    }

    /// `_failureReasonByFile.delete(file)`.
    pub(super) fn forget_reason(&self, file: &File) {
        let object: &js_sys::Object = file.as_ref();
        self.weak_map().delete(object);
    }

    /// Say what a refusal of the list or a failure of the shrink means, with the translator of the
    /// page.
    pub(super) fn translate_with(
        &self,
    ) -> impl FnMut(&str, Option<&aiia_ui_core::i18n::Params>) -> String {
        let words = self.words();
        move |key, params| match params {
            Some(params) => words.translate(key, Some(&args_of(params))),
            None => words.translate(key, None),
        }
    }
}

impl aiia_ui_core::image_rules::ListHost<File> for Strip<'_> {
    fn render(&mut self, entry: &Entry<File>, loading: bool) {
        self.page.schedule_draw(entry.clone(), loading);
    }

    fn remove_preview(&mut self, id: &str) {
        if let Some(element) = ImagePage::preview_element(id) {
            element.remove();
        }
        let old = self.page.tiles.borrow_mut().remove(id).unwrap_or_default();
        self.page.graveyard.borrow_mut().extend(old);
    }

    fn clear_previews(&mut self) {
        dom::clear(self.page.els().image_previews.as_ref());
        let old: Vec<Listener> = self
            .page
            .tiles
            .borrow_mut()
            .drain()
            .flat_map(|(_, listeners)| listeners)
            .collect();
        self.page.graveyard.borrow_mut().extend(old);
    }

    fn counter(&mut self, count: usize) {
        dom::set_text(self.page.els().image_count.as_ref(), &count.to_string());
    }

    fn visibility(&mut self, visible: bool) {
        let els = self.page.els();
        let container: &Element = els.image_preview_container.as_ref();
        if visible {
            dom::remove_class(container, "hidden");
            dom::add_class(container, "visible");
        } else {
            dom::add_class(container, "hidden");
            dom::remove_class(container, "visible");
        }
    }

    fn create_object_url(&mut self, file: &File) -> Option<String> {
        self.page.create_object_url(file)
    }

    fn revoke_object_url(&mut self, url: &str) {
        self.page.revoke_object_url(url);
    }

    fn report_failure(&mut self, reason: &str) {
        let message = self.page.words().translate(
            "status.imageError",
            Some(&args_of(&aiia_ui_core::i18n::Params::from([(
                "reason".to_owned(),
                aiia_ui_core::jscompat::JsValue::String(reason.to_owned()),
            )]))),
        );
        self.page.report(self.file.as_ref(), &message, Some(reason));
    }
}

/// The host of the registry of object URLs.
pub(super) struct UrlOps<'a> {
    page: &'a ImagePage,
}

impl UrlHost for UrlOps<'_> {
    fn revoke_object_url(&mut self, url: &str) -> Result<(), String> {
        Url::revoke_object_url(url)
            .map_err(|error| aiia_ui_web::WebError::from_js(&error).to_string())
    }

    fn can_set_interval(&self) -> bool {
        true
    }

    fn document_hidden(&self) -> bool {
        visibility::is_hidden()
    }

    fn set_interval(&mut self, every_ms: u64) -> u64 {
        let page = self.page;
        let id = page.next_interval.get() + 1;
        page.next_interval.set(id);
        let weak = page.me.clone();
        let token = page.ctx.scheduler().every(
            u32::try_from(every_ms).unwrap_or(u32::MAX),
            Box::new(move || {
                if let Some(page) = ImagePage::live(&weak) {
                    page.registry
                        .borrow_mut()
                        .cleanup_expired(page.now(), &mut page.urls());
                }
            }),
        );
        page.intervals.borrow_mut().insert(id, token);
        id
    }

    fn clear_interval(&mut self, id: u64) {
        // The token may belong to the interval that is running now. The closure of a running call
        // is freed when the call returns, so dropping it here is safe.
        let token = self.page.intervals.borrow_mut().remove(&id);
        drop(token);
    }

    fn urls_in_use(&mut self) -> BTreeSet<String> {
        let mut urls: BTreeSet<String> = self
            .page
            .composer
            .borrow()
            .preview_urls()
            .into_iter()
            .collect();
        self.page.ctx.per_task.with_value(|records| {
            for record in records.values() {
                urls.extend(
                    record
                        .images
                        .iter()
                        .filter_map(|item| item.preview_url.clone()),
                );
            }
        });
        urls
    }
}
