//! The pictures of the composer (slice S6): the page side of `image-upload.js`.
//!
//! The rules are in `aiia_ui_core::image_rules` and are replayed against the recorded old script.
//! This module is what the browser adds to them: the strip of tiles, the large view, the canvas that
//! shrinks a picture, the object URLs, and the listeners for the picker, the paste and the drop.
//!
//! [`ImagePage`] is the one object of the slice. It owns the list ([`Composer`]), the registry of
//! object URLs, the large view and the three pieces of state that the old script kept in module
//! variables. Each listener holds a `Weak` pointer to it, so a torn-down page leaves nothing
//! behind that could run.
//!
//! The other slices reach the slice through `seams::Images`. Three more calls that they need are
//! plain methods here, and the file `docs/rust-rewrite/api/ui-s6-images.md` lists the glue that
//! turns them into the traits of those slices.

mod codec;
mod exports;
mod intake;
mod pool;
mod strip;
mod viewer;
mod wire;
mod words;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};

use aiia_ui_core::image_rules::{
    Composer, Drag, Entry, FileMeta, Item, Modal, PickedFile, UrlRegistry, Wait, with_file,
};
use aiia_ui_core::jscompat;
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::els::Els;
use aiia_ui_web::events::Listener;
use aiia_ui_web::http::FilePart;
use aiia_ui_web::timers::TimerToken;
use leptos::prelude::{GetUntracked, UpdateValue, WithValue};
use web_sys::{File, HtmlElement};

use crate::app_ctx::AppCtx;
use crate::seams::{Images, LocalFuture};
use crate::state::TaskId;
use pool::{Notify, Pool};
use words::PageWords;

/// Log a failure of a browser call that the page can do nothing about. A silent `let _ =` would
/// hide a programming error, and a panic would take the page down.
fn warn(context: &str, value: &wasm_bindgen::JsValue) {
    web_sys::console::warn_2(&wasm_bindgen::JsValue::from_str(context), value);
}

/// A picture of the composer, with the file that the browser holds. The page state keeps copies of
/// it for a task that is not on screen.
pub type ImageItem = Item<File>;

/// The longest that an answer waits for pictures that are still being shrunk.
pub const PROCESSING_WAIT_MS: u32 = 10_000;

/// The state and the services of the picture code.
pub struct ImagePage {
    ctx: AppCtx,
    me: Weak<ImagePage>,
    /// `selectedImages`.
    composer: RefCell<Composer<File>>,
    /// `objectURLs`, `urlCreationTime` and `objectURLCleanupIntervalId`.
    registry: RefCell<UrlRegistry>,
    /// The intervals that the registry asked for, by the id that it holds.
    intervals: RefCell<HashMap<u64, TimerToken>>,
    next_interval: Cell<u64>,
    /// `_imageModalPreviouslyFocusedElement`, `_imageModalKeydownHandlersAttached`,
    /// `_imageModalSource` and `_imageModalOpenSerial`.
    modal: RefCell<Modal<HtmlElement>>,
    modal_keys: RefCell<Vec<Listener>>,
    modal_loads: RefCell<Vec<Listener>>,
    /// `_failureReasonByFile`. A weak map, so a file that nobody holds takes its reason with it.
    reasons: RefCell<Option<js_sys::WeakMap>>,
    /// The ids of the pictures whose shrink has not ended: the pictures with a `processing`
    /// promise that is still pending.
    shrinking: RefCell<HashSet<String>>,
    ended: Notify,
    /// The drop of files on the page.
    drag: RefCell<Drag>,
    pool: Pool,
    /// The listeners of the tiles, by the id of the picture.
    tiles: RefCell<HashMap<String, Vec<Listener>>>,
    /// Listeners that a tile let go of while one of them may be running. They are dropped at the next
    /// frame that draws.
    graveyard: RefCell<Vec<Listener>>,
    /// The images that wait for their `load` before a tile is drawn again.
    previews: RefCell<Vec<PreviewLoad>>,
}

struct PreviewLoad {
    done: Rc<Cell<bool>>,
    _listener: Listener,
    _image: web_sys::HtmlImageElement,
}

impl ImagePage {
    pub(crate) fn new(ctx: AppCtx) -> Rc<Self> {
        Rc::new_cyclic(|me| ImagePage {
            ctx,
            me: me.clone(),
            composer: RefCell::new(Composer::new()),
            registry: RefCell::new(UrlRegistry::new()),
            intervals: RefCell::new(HashMap::new()),
            next_interval: Cell::new(0),
            modal: RefCell::new(Modal::new()),
            modal_keys: RefCell::new(Vec::new()),
            modal_loads: RefCell::new(Vec::new()),
            reasons: RefCell::new(None),
            shrinking: RefCell::new(HashSet::new()),
            ended: Notify::default(),
            drag: RefCell::new(Drag::new()),
            pool: Pool::default(),
            tiles: RefCell::new(HashMap::new()),
            graveyard: RefCell::new(Vec::new()),
            previews: RefCell::new(Vec::new()),
        })
    }

    fn els(&self) -> Rc<Els> {
        self.ctx.els()
    }

    fn now(&self) -> f64 {
        self.ctx.clock().now_ms()
    }

    fn words(&self) -> PageWords {
        PageWords::new(self.ctx)
    }

    /// `showStatus(message, kind)`.
    fn say(&self, message: &str, kind: StatusKind) {
        self.ctx.seams().status.status(message, kind);
    }

    /// The same, for a line that the rules made.
    fn say_status(&self, status: &aiia_ui_core::image_rules::Status) {
        let text = self.words().status_text(status);
        self.say(&text, words::kind_of(status.level));
    }

    /// `id = Date.now() + Math.random()`, as the text that names the tile.
    fn new_id(&self) -> String {
        jscompat::number_to_string(self.now() + js_sys::Math::random())
    }

    /// What `addImageToList` reads of a picked file.
    fn picked(file: &File) -> PickedFile {
        PickedFile {
            meta: FileMeta::new(&file.name(), &file.type_(), file.size()),
            last_modified: Some(file.last_modified()),
        }
    }

    /// `removeImage(id)`: what the remove button of a tile does.
    pub fn remove_image(&self, id: &str) {
        self.composer.borrow_mut().remove(id, &mut self.strip(None));
    }

    /// `clearAllImages`.
    pub fn clear_all_images(&self) {
        self.composer.borrow_mut().clear_all(&mut self.strip(None));
    }

    /// `cleanupOnPageExit(event)`. A page that goes into the back-forward cache keeps its pictures
    /// and only stops its interval. A page that is gone lets go of everything.
    pub fn cleanup_on_page_exit(&self, persisted: bool) {
        if persisted {
            self.registry.borrow_mut().stop_periodic(&mut self.urls());
            return;
        }
        // The old script destroys the hourglass and empties its container here. The animation
        // seam does the same when it retires, and the page is gone either way.
        self.ctx.seams().animations.retire();
        self.registry.borrow_mut().cleanup_all(&mut self.urls());
        self.clear_all_images();
    }

    /// `selectedImages` as it is now, every item, also one that is still loading.
    pub fn current(&self) -> Vec<ImageItem> {
        self.composer.borrow().items()
    }

    /// Make `items` the list and draw the strip from them, without revoking an object URL.
    pub fn replace(&self, items: &[ImageItem]) {
        self.composer
            .borrow_mut()
            .replace(items, &mut self.strip(None));
    }

    /// Run `work` over the lists that a task switch parked. It gives `None` when the page context
    /// is already gone, which a late shrink can meet after the page was left.
    fn with_parked<R>(&self, work: impl FnOnce(&mut [&mut Vec<ImageItem>]) -> R) -> Option<R> {
        self.ctx.per_task.try_update_value(|records| {
            let mut lists: Vec<&mut Vec<ImageItem>> = records
                .values_mut()
                .map(|record| &mut record.images)
                .collect();
            work(&mut lists)
        })
    }

    /// The pictures that go out with the answer of a task: the composer's for the task on screen,
    /// the parked ones for another. Only those with a file.
    fn entries_of(&self, id: &TaskId) -> Vec<Entry<File>> {
        if self.ctx.active.get_untracked().as_ref() == Some(id) {
            return self
                .composer
                .borrow()
                .entries()
                .into_iter()
                .filter(|entry| entry.get().file.is_some())
                .collect();
        }
        self.ctx.per_task.with_value(|records| {
            records
                .get(id)
                .map(|record| {
                    with_file(&record.images)
                        .into_iter()
                        .map(Entry::detached)
                        .collect()
                })
                .unwrap_or_default()
        })
    }

    /// `waitForImageProcessing(images)`: wait until every picture that is still being shrunk has
    /// ended, or until `PROCESSING_WAIT_MS` have passed, and give the pictures to send at the
    /// places of `entries`.
    async fn wait_for(&self, entries: Vec<Entry<File>>) -> Vec<Option<ImageItem>> {
        let mut wait = Wait::new(entries.clone(), |id| self.shrinking.borrow().contains(id));
        if !wait.is_over() {
            let timed_out = Rc::new(Cell::new(false));
            let flag = Rc::clone(&timed_out);
            let weak = self.me.clone();
            let _timer = self.ctx.scheduler().after(
                PROCESSING_WAIT_MS,
                Box::new(move || {
                    flag.set(true);
                    if let Some(page) = ImagePage::live(&weak) {
                        page.ended.wake();
                    }
                }),
            );
            loop {
                let seen = self.ended.count();
                for entry in &entries {
                    let id = entry.get().id.clone();
                    if !self.shrinking.borrow().contains(&id) {
                        wait.completed(&id);
                    }
                }
                if wait.is_over() || timed_out.get() {
                    break;
                }
                self.ended.moved_from(seen).await;
            }
        }
        let composer = self.composer.borrow();
        self.ctx.per_task.with_value(|records| {
            let parked: Vec<&Vec<ImageItem>> =
                records.values().map(|record| &record.images).collect();
            wait.settle(&composer, &parked)
        })
    }

    /// The pictures of the composer as the Submit button sends them, at their places: a picture
    /// that has no file, or that the wait dropped, is `None`.
    pub async fn composer_files(&self) -> Vec<Option<File>> {
        let entries = self.composer.borrow().entries();
        self.wait_for(entries)
            .await
            .into_iter()
            .map(|item| item.and_then(|item| item.file))
            .collect()
    }

    /// The pictures that go out with the answer of a task whose countdown ended, in order, only
    /// those that have a file.
    pub async fn task_files(&self, id: &TaskId) -> Vec<File> {
        let entries = self.entries_of(id);
        self.wait_for(entries)
            .await
            .into_iter()
            .filter_map(|item| item.and_then(|item| item.file))
            .collect()
    }
}

impl Images for ImagePage {
    fn collect(&self, id: &TaskId) -> Vec<ImageItem> {
        self.entries_of(id).iter().map(Entry::snapshot).collect()
    }

    fn clear(&self) {
        self.clear_all_images();
    }

    fn count(&self) -> usize {
        self.composer.borrow().len()
    }

    // The two calls of the Submit button (S4). The answer waits for the shrinking, so the future
    // holds the page and not a borrow of it. A page that was torn down meanwhile sends no files.
    fn composer_files(&self) -> LocalFuture<Vec<Option<FilePart>>> {
        let me = self.me.clone();
        Box::pin(async move {
            let Some(page) = ImagePage::live(&me) else {
                return Vec::new();
            };
            let files = page.composer_files().await;
            files
                .into_iter()
                .map(|file| file.map(FilePart::Browser))
                .collect()
        })
    }

    fn task_files(&self, id: &TaskId) -> LocalFuture<Vec<FilePart>> {
        let me = self.me.clone();
        let id = id.clone();
        Box::pin(async move {
            let Some(page) = ImagePage::live(&me) else {
                return Vec::new();
            };
            let files = page.task_files(&id).await;
            files.into_iter().map(FilePart::Browser).collect()
        })
    }

    fn current(&self) -> Vec<ImageItem> {
        ImagePage::current(self)
    }

    fn replace(&self, images: &[ImageItem]) {
        ImagePage::replace(self, images);
    }
}

// The page that is running, for the exports that the browser test calls.
thread_local! {
    static ACTIVE: RefCell<Option<Rc<ImagePage>>> = const { RefCell::new(None) };
}

fn active() -> Option<Rc<ImagePage>> {
    ACTIVE.with(|slot| slot.borrow().clone())
}

impl ImagePage {
    /// Whether this page is the one that runs. A shrink or a pause that was in flight can end
    /// after the page was torn down, and the context panics when it is used then. Every
    /// continuation of such work asks this first.
    pub(super) fn running(&self) -> bool {
        ACTIVE.with(|slot| {
            slot.borrow()
                .as_ref()
                .is_some_and(|page| std::ptr::eq(Rc::as_ptr(page), self))
        })
    }

    /// The page behind `weak`, when it still runs. A callback of a timer, a frame or a tile uses
    /// this in place of `Weak::upgrade`, because it can fire after the teardown.
    pub(super) fn live(weak: &Weak<Self>) -> Option<Rc<Self>> {
        weak.upgrade().filter(|page| page.running())
    }
}

/// Empties the slot of [`ACTIVE`] when the context lets go of its guards.
struct ActiveSlot;

impl Drop for ActiveSlot {
    fn drop(&mut self) {
        ACTIVE.with(|slot| slot.borrow_mut().take());
    }
}

/// The `init` of slice S6: `initializeImageFeatures`, `_initImageModalOnce`,
/// `setupObjectURLCleanupLifecycle` and the `pagehide` listener of `image-upload.js`.
///
/// A context without a browser behind it, as the host tests build, has no elements to wire, and
/// nothing starts.
pub fn init(ctx: &AppCtx) {
    if ctx.env().els.is_none() {
        return;
    }
    let page = ImagePage::new(*ctx);
    ctx.update_seams(|seams| {
        seams.images = page.clone();
        seams.viewer = page.clone();
    });
    let guards = wire::start(&page);
    ctx.keep(guards);
    ACTIVE.with(|slot| *slot.borrow_mut() = Some(Rc::clone(&page)));
    ctx.keep(ActiveSlot);
}
