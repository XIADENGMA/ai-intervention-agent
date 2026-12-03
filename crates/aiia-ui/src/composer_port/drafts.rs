//! Drafts of unfinished answers: the timers and the page reads of `feedback_drafts.js`.
//!
//! The rules are in `aiia_ui_core::drafts`: what the document in `localStorage` holds, how long a
//! draft lives, and which timer action follows each event. This module owns the timers, reads the
//! page for the rules and writes their changes back.
//!
//! The memory cache of the old script is `window.taskTextareaContents`, which the composer also
//! uses to park the text of a task. Here both are the `text` of the record of the task in
//! `ctx.per_task`. A call builds the cache from the records, runs the rule and writes back the
//! texts that the rule added or changed. Records are visited in the order of their ids, because
//! the map of records has no order of its own. The order matters only when more than 50 drafts
//! are written in one moment, and then the old script kept those that were typed first.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use aiia_ui_core::drafts::{
    DraftSession, INPUT_DEBOUNCE_MS, InitOutcome, Memory, PageState, SYNC_INTERVAL_MS, TimerActions,
};
use aiia_ui_core::storage::{Storage, StorageError};
use aiia_ui_web::storage::Store;
use aiia_ui_web::timers::TimerToken;
use leptos::prelude::*;
use serde_json::Value;

use super::ComposerView;
use crate::app_ctx::AppCtx;
use crate::state::TaskId;

/// `localStorage` as the rules see it. The store folds a refused call into a `false`, and the
/// rules want an error to say "not available".
pub struct StoreAdapter(Rc<dyn Store>);

impl StoreAdapter {
    pub fn new(store: Rc<dyn Store>) -> Self {
        Self(store)
    }
}

impl Storage for StoreAdapter {
    fn get_item(&self, key: &str) -> Result<Option<String>, StorageError> {
        Ok(self.0.get(key))
    }

    fn set_item(&mut self, key: &str, value: &str) -> Result<(), StorageError> {
        if self.0.set(key, value) {
            Ok(())
        } else {
            Err(StorageError("the browser refused the write".to_owned()))
        }
    }

    fn remove_item(&mut self, key: &str) -> Result<(), StorageError> {
        if self.0.remove(key) {
            Ok(())
        } else {
            Err(StorageError("the browser refused the removal".to_owned()))
        }
    }
}

#[derive(Default)]
struct Timers {
    debounce: Option<TimerToken>,
    interval: Option<TimerToken>,
}

struct Inner {
    ctx: AppCtx,
    view: Rc<dyn ComposerView>,
    session: RefCell<DraftSession<StoreAdapter>>,
    timers: RefCell<Timers>,
}

/// The drafts of the page. Dropping the last handle cancels the timers.
#[derive(Clone)]
pub struct Drafts {
    inner: Rc<Inner>,
}

impl Drafts {
    pub fn new(ctx: &AppCtx, view: Rc<dyn ComposerView>) -> Self {
        Self {
            inner: Rc::new(Inner {
                ctx: *ctx,
                view,
                session: RefCell::new(DraftSession::new(StoreAdapter::new(ctx.local()))),
                timers: RefCell::new(Timers::default()),
            }),
        }
    }

    /// `init`: read the stored drafts into the records, and start the 30 s timer or, in a page that
    /// is hidden, write at once. `None` when the browser has no usable storage, and then the page
    /// installs no listener at all.
    pub fn start(&self, hidden: bool) -> Option<InitOutcome> {
        let outcome = self.with_page(|session, page, now| session.init(hidden, page, now))?;
        self.apply(outcome.actions);
        Some(outcome)
    }

    /// An `input` event of the answer box: save the box under the active task 500 ms after the
    /// last one.
    pub fn on_input(&self) {
        let actions = self.inner.session.borrow_mut().on_input();
        self.apply(actions);
        let weak = Rc::downgrade(&self.inner);
        let token = self.inner.ctx.scheduler().after(
            u32::try_from(INPUT_DEBOUNCE_MS).unwrap_or(u32::MAX),
            Box::new(move || Self::debounce_fired(&weak)),
        );
        self.inner.timers.borrow_mut().debounce = Some(token);
    }

    /// `visibilitychange`: write everything and stop the timer when the page goes to the
    /// background, read the store and start the timer when it comes back.
    pub fn on_visibility(&self, hidden: bool) {
        let actions = self
            .with_page(|session, page, now| session.handle_visibility_change(hidden, page, now));
        self.apply(actions);
    }

    /// `pagehide`: the memory cache first, then the answer box.
    pub fn on_page_hide(&self) {
        let (_, actions) =
            self.with_page(|session, page, now| session.flush_for_page_exit(page, now));
        self.apply(actions);
    }

    fn debounce_fired(weak: &Weak<Inner>) {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let active = inner.ctx.active.get_untracked();
        let text = inner.view.text();
        let now = inner.ctx.clock().now_ms();
        inner.session.borrow_mut().on_debounce_fire(
            active.as_ref().map(TaskId::as_str),
            &text,
            now,
        );
    }

    fn sync_tick(weak: &Weak<Inner>) {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let memory = memory_of(&inner.ctx);
        let now = inner.ctx.clock().now_ms();
        inner.session.borrow_mut().on_sync_tick(&memory, now);
    }

    /// Carry out what a rule asked of the timers. A cleared timer is dropped here, outside the
    /// callback of any timer, because every caller is an event handler.
    fn apply(&self, actions: TimerActions) {
        let mut timers = self.inner.timers.borrow_mut();
        if actions.clear_debounce {
            timers.debounce = None;
        }
        if actions.clear_interval {
            timers.interval = None;
        }
        if actions.start_interval {
            let weak = Rc::downgrade(&self.inner);
            let token = self.inner.ctx.scheduler().every(
                u32::try_from(SYNC_INTERVAL_MS).unwrap_or(u32::MAX),
                Box::new(move || Self::sync_tick(&weak)),
            );
            timers.interval = Some(token);
        }
    }

    /// Run a rule on the page: the cache built from the records, the active task and the box. The
    /// texts that the rule left in the cache go back to the records.
    fn with_page<R>(
        &self,
        work: impl FnOnce(&mut DraftSession<StoreAdapter>, PageState<'_>, f64) -> R,
    ) -> R {
        let inner = &self.inner;
        let mut memory = memory_of(&inner.ctx);
        let before = memory.clone();
        let active = inner.ctx.active.get_untracked();
        let text = inner.view.text();
        let now = inner.ctx.clock().now_ms();
        let result = {
            let mut session = inner.session.borrow_mut();
            let page = PageState {
                memory: &mut memory,
                active_task_id: active.as_ref().map(TaskId::as_str),
                textarea: Some(&text),
            };
            work(&mut session, page, now)
        };
        write_back(&inner.ctx, &before, &memory);
        result
    }
}

/// The memory cache: the parked text of every task that has one.
fn memory_of(ctx: &AppCtx) -> Memory {
    ctx.per_task.with_value(|records| {
        let mut texts: Vec<(&TaskId, &String)> = records
            .iter()
            .filter_map(|(id, local)| local.text.as_ref().map(|text| (id, text)))
            .collect();
        texts.sort_unstable_by(|a, b| a.0.cmp(b.0));
        texts
            .into_iter()
            .map(|(id, text)| (id.as_str().to_owned(), Value::String(text.clone())))
            .collect()
    })
}

/// Put the texts that a rule added or changed into the records of their tasks.
fn write_back(ctx: &AppCtx, before: &Memory, after: &Memory) {
    for (id, value) in after {
        let Some(text) = value.as_str() else {
            continue;
        };
        if before.get(id).and_then(Value::as_str) == Some(text) {
            continue;
        }
        ctx.with_task_local(&TaskId::new(id.clone()), |local| {
            local.text = Some(text.to_owned());
        });
    }
}

#[cfg(test)]
mod tests {
    use aiia_ui_core::drafts::STORAGE_KEY;
    use leptos::reactive::owner::Owner;
    use serde_json::json;

    use super::*;
    use crate::app_ctx::Handles;
    use crate::composer_port::doubles::FakeComposerView;

    struct Rig {
        ctx: AppCtx,
        handles: Handles,
        field: Rc<FakeComposerView>,
        drafts: Drafts,
    }

    fn with_rig(work: impl FnOnce(Rig)) {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, handles) = AppCtx::for_tests();
            let field = Rc::new(FakeComposerView::default());
            let drafts = Drafts::new(&ctx, field.clone());
            work(Rig {
                ctx,
                handles,
                field,
                drafts,
            });
        });
        owner.cleanup();
    }

    fn stored(rig: &Rig) -> Value {
        let raw = aiia_ui_web::storage::Store::get(&*rig.handles.local, STORAGE_KEY)
            .expect("the document was written");
        serde_json::from_str::<Value>(&raw).expect("the document is JSON")["drafts"].clone()
    }

    fn texts_of(value: &Value) -> Vec<(String, String)> {
        value
            .as_object()
            .map(|drafts| {
                drafts
                    .iter()
                    .map(|(id, draft)| {
                        (id.clone(), draft["text"].as_str().unwrap_or("").to_owned())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn typing_saves_the_box_under_the_active_task_after_500_ms() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("a")));
            rig.drafts.start(false);
            rig.field.set_text("hello");
            rig.drafts.on_input();
            rig.handles.advance(499);
            assert!(
                rig.handles.local.is_empty(),
                "nothing is written before the delay"
            );
            rig.handles.advance(1);
            assert_eq!(
                texts_of(&stored(&rig)),
                [("a".to_owned(), "hello".to_owned())]
            );
        });
    }

    #[test]
    fn a_second_key_moves_the_save_and_only_the_last_text_is_written() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("a")));
            rig.drafts.start(false);
            rig.field.set_text("he");
            rig.drafts.on_input();
            rig.handles.advance(400);
            rig.field.set_text("hello");
            rig.drafts.on_input();
            rig.handles.advance(400);
            assert!(
                rig.handles.local.is_empty(),
                "the first timer was cancelled"
            );
            rig.handles.advance(100);
            assert_eq!(
                texts_of(&stored(&rig)),
                [("a".to_owned(), "hello".to_owned())]
            );
        });
    }

    #[test]
    fn emptying_the_box_removes_the_draft() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("a")));
            rig.drafts.start(false);
            rig.field.set_text("hello");
            rig.drafts.on_input();
            rig.handles.advance(500);
            rig.field.set_text("");
            rig.drafts.on_input();
            rig.handles.advance(500);
            assert!(texts_of(&stored(&rig)).is_empty());
        });
    }

    #[test]
    fn with_no_active_task_the_save_does_nothing() {
        with_rig(|rig| {
            rig.drafts.start(false);
            rig.field.set_text("orphan");
            rig.drafts.on_input();
            rig.handles.advance(500);
            assert_eq!(rig.handles.local.len(), 0);
        });
    }

    #[test]
    fn a_stored_draft_comes_back_into_the_record_of_its_task_at_start() {
        with_rig(|rig| {
            let now = rig.ctx.clock().now_ms();
            let document = json!({
                "schema_version": 1,
                "drafts": { "a": { "text": "from before", "saved_at": now } },
                "saved_at": now,
            });
            aiia_ui_web::storage::Store::set(
                &*rig.handles.local,
                STORAGE_KEY,
                &document.to_string(),
            );
            rig.drafts.start(false);
            let parked = rig
                .ctx
                .per_task
                .with_value(|records| records.get(&TaskId::from("a")).and_then(|l| l.text.clone()));
            assert_eq!(parked.as_deref(), Some("from before"));
        });
    }

    #[test]
    fn hiding_the_page_writes_the_box_and_the_parked_texts_and_stops_the_timer() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("a")));
            rig.ctx
                .with_task_local(&TaskId::from("b"), |l| l.text = Some("parked b".into()));
            rig.drafts.start(false);
            rig.field.set_text("typing a");
            rig.drafts.on_visibility(true);
            let written = texts_of(&stored(&rig));
            assert!(written.contains(&("a".to_owned(), "typing a".to_owned())));
            assert!(written.contains(&("b".to_owned(), "parked b".to_owned())));
            assert_eq!(
                rig.ctx
                    .with_task_local(&TaskId::from("a"), |l| l.text.clone())
                    .as_deref(),
                Some("typing a"),
                "the box also reaches the record"
            );
            assert_eq!(rig.handles.scheduler.pending(), 0, "the 30 s timer is gone");
            rig.drafts.on_visibility(false);
            assert_eq!(rig.handles.scheduler.pending(), 1, "and it is back");
        });
    }

    #[test]
    fn the_30_s_tick_writes_the_records_and_a_record_that_left_drops_out() {
        with_rig(|rig| {
            rig.drafts.start(false);
            rig.ctx
                .with_task_local(&TaskId::from("a"), |l| l.text = Some("kept".into()));
            rig.ctx
                .with_task_local(&TaskId::from("b"), |l| l.text = Some("also kept".into()));
            rig.handles.advance(30_000);
            assert_eq!(texts_of(&stored(&rig)).len(), 2);
            rig.ctx.clear_task_local(&TaskId::from("b"));
            rig.handles.advance(30_000);
            assert_eq!(
                texts_of(&stored(&rig)),
                [("a".to_owned(), "kept".to_owned())]
            );
        });
    }

    #[test]
    fn a_page_that_starts_hidden_writes_at_once_and_runs_no_timer() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("a")));
            rig.field.set_text("typed before start");
            let outcome = rig.drafts.start(true).expect("storage works");
            assert!(!outcome.has_interval);
            assert_eq!(rig.handles.scheduler.pending(), 0);
            assert_eq!(texts_of(&stored(&rig)).len(), 1);
        });
    }

    #[test]
    fn without_usable_storage_nothing_starts() {
        let owner = Owner::new();
        owner.with(|| {
            let (mut env, _) = crate::app_ctx::Env::doubles();
            env.local = Rc::new(aiia_ui_web::storage::MemoryStore::blocked());
            let ctx = AppCtx::new(env, crate::seams::Seams::doubles());
            let drafts = Drafts::new(&ctx, Rc::new(FakeComposerView::default()));
            assert!(drafts.start(false).is_none());
        });
        owner.cleanup();
    }

    #[test]
    fn page_hide_flushes_like_a_hidden_page() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("a")));
            rig.drafts.start(false);
            rig.field.set_text("last words");
            rig.drafts.on_page_hide();
            assert_eq!(
                texts_of(&stored(&rig)),
                [("a".to_owned(), "last words".to_owned())]
            );
        });
    }
}
