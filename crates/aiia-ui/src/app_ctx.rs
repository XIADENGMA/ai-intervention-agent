//! The context that every slice of the page receives: the state of `architecture.md` section 4
//! and the services that reach the browser.
//!
//! [`AppCtx`] is `Copy`. It holds Leptos signals and handles into the arena, so a closure can
//! capture it by value. Data that is not `Send`, such as the elements of the shell and the
//! `Rc` services, lives in the arena's local storage, where it is reached only from the thread
//! that made it. That is the one thread of the page.
//!
//! A slice reads the context with [`AppCtx::expect`] or gets it as the argument of its `init`
//! function. It never keeps a service of its own: it asks [`AppCtx`] for the service when it needs
//! it, so a test can build a context from doubles and run the same code.

use std::any::Any;
use std::rc::Rc;

use aiia_types::page::FeedbackPrompts;
use aiia_ui_core::lang::Lang;
use aiia_ui_web::clock::{Clock, ManualClock, SystemClock};
use aiia_ui_web::els::Els;
use aiia_ui_web::http::{Http, RoutedHttp, WebHttp};
use aiia_ui_web::spawn::{ManualSpawner, Spawner, WebSpawner};
use aiia_ui_web::storage::{MemoryStore, Store, WebStore};
use aiia_ui_web::timers::{ManualScheduler, Scheduler, WebScheduler};
use leptos::prelude::*;
use leptos::reactive::owner::LocalStorage;

use crate::seams::{Seams, TaskStore};
use crate::state::{
    ConnState, NewTaskHintState, PerTask, Settings, Task, TaskId, TaskLocal, Theme, TypingStamp,
    Unsent,
};

/// The services that reach the browser. Each is a trait object, so a test can swap it.
#[derive(Clone)]
pub struct Env {
    /// The elements of the shell. `None` only in a context that tests built without a browser.
    pub els: Option<Rc<Els>>,
    pub http: Rc<dyn Http>,
    /// `localStorage`.
    pub local: Rc<dyn Store>,
    /// `sessionStorage`.
    pub session: Rc<dyn Store>,
    pub clock: Rc<dyn Clock>,
    pub scheduler: Rc<dyn Scheduler>,
    pub spawner: Rc<dyn Spawner>,
}

impl Env {
    /// The services of the page. `language` answers which language is on screen, for the
    /// `Accept-Language` header of the page's own API requests.
    pub fn web(els: Els, language: impl Fn() -> String + 'static) -> Self {
        Self {
            els: Some(Rc::new(els)),
            http: Rc::new(WebHttp::new().with_language(language)),
            local: Rc::new(WebStore::local()),
            session: Rc::new(WebStore::session()),
            clock: Rc::new(SystemClock),
            scheduler: Rc::new(WebScheduler),
            spawner: Rc::new(WebSpawner::default()),
        }
    }

    /// Services that run on the host, and the handles that drive them.
    pub fn doubles() -> (Self, Handles) {
        let handles = Handles {
            http: Rc::new(RoutedHttp::new()),
            local: Rc::new(MemoryStore::new()),
            session: Rc::new(MemoryStore::new()),
            clock: Rc::new(ManualClock::new(1_700_000_000_000.0)),
            scheduler: ManualScheduler::new(),
            spawner: ManualSpawner::new(),
        };
        let env = Self {
            els: None,
            http: handles.http.clone(),
            local: handles.local.clone(),
            session: handles.session.clone(),
            clock: handles.clock.clone(),
            scheduler: Rc::new(handles.scheduler.clone()),
            spawner: Rc::new(handles.spawner.clone()),
        };
        (env, handles)
    }
}

/// The concrete doubles behind an [`Env`] made by [`Env::doubles`], for a test to move.
#[derive(Clone)]
pub struct Handles {
    pub http: Rc<RoutedHttp>,
    pub local: Rc<MemoryStore>,
    pub session: Rc<MemoryStore>,
    pub clock: Rc<ManualClock>,
    pub scheduler: ManualScheduler,
    pub spawner: ManualSpawner,
}

impl Handles {
    /// Run every spawned task as far as it goes. A task that waits for an answer that a test
    /// has not released stays where it is.
    pub fn settle(&self) {
        self.spawner.run_until_stalled();
    }

    /// Let `ms` pass. The timers that fall due run, both clocks move, and then the spawned tasks
    /// run, since a timer may have woken one.
    pub fn advance(&self, ms: u32) {
        self.scheduler.advance(ms);
        self.clock.advance(f64::from(ms));
        self.spawner.run_until_stalled();
    }
}

/// One struct of state and services. See `architecture.md` section 4 for what each field replaces.
#[derive(Clone, Copy)]
pub struct AppCtx {
    /// `currentTasks`.
    pub tasks: RwSignal<Vec<Task>>,
    /// `activeTaskId`.
    pub active: RwSignal<Option<TaskId>>,
    /// `serverTimeOffset`: the server's clock minus the page's, in milliseconds.
    pub offset_ms: RwSignal<i64>,
    /// The eight maps keyed by task id of `multi_task.js:2-142`, as one record per task.
    pub per_task: StoredValue<PerTask>,
    /// `feedbackPrompts`.
    pub prompts: RwSignal<FeedbackPrompts>,
    /// `_sseConnected` and the words of the status dot.
    pub conn: RwSignal<ConnState>,
    /// `lastFeedbackTypingAtMs` and the gate of the typing extension. Not reactive on purpose.
    pub typing: StoredValue<TypingStamp>,
    pub settings: RwSignal<Settings>,
    /// The language on screen. Written by [`crate::i18n::I18n`].
    pub lang: RwSignal<Lang>,
    pub theme: RwSignal<Theme>,
    pub unsent: RwSignal<Option<Unsent>>,
    /// `pendingNewTaskCount` and `pendingNewTaskSummary`.
    pub new_task_hint: RwSignal<NewTaskHintState>,
    /// `hasLoadedTaskSnapshot`.
    pub snapshot_loaded: RwSignal<bool>,
    env: StoredValue<Env, LocalStorage>,
    seams: StoredValue<Seams, LocalStorage>,
    kept: StoredValue<Vec<Box<dyn Any>>, LocalStorage>,
}

impl AppCtx {
    /// Make the context. Call it inside the [`leptos::reactive::owner::Owner`] that the page
    /// lives in, so that [`AppCtx::dispose`] and a drop of that owner free the signals.
    pub fn new(env: Env, seams: Seams) -> Self {
        Self::with_lang(env, seams, RwSignal::new(Lang::DEFAULT))
    }

    /// Like [`AppCtx::new`], with a language signal that exists already. The boot needs this
    /// because the HTTP service of the [`Env`] reads the language, and the service comes first.
    pub fn with_lang(env: Env, seams: Seams, lang: RwSignal<Lang>) -> Self {
        Self {
            tasks: RwSignal::new(Vec::new()),
            active: RwSignal::new(None),
            offset_ms: RwSignal::new(0),
            per_task: StoredValue::new(PerTask::new()),
            prompts: RwSignal::new(FeedbackPrompts::default()),
            conn: RwSignal::new(ConnState::default()),
            typing: StoredValue::new(TypingStamp::default()),
            settings: RwSignal::new(Settings::default()),
            lang,
            theme: RwSignal::new(Theme::default()),
            unsent: RwSignal::new(None),
            new_task_hint: RwSignal::new(NewTaskHintState::default()),
            snapshot_loaded: RwSignal::new(false),
            env: StoredValue::new_local(env),
            seams: StoredValue::new_local(seams),
            kept: StoredValue::new_local(Vec::new()),
        }
    }

    /// A context made of doubles, with the handles that drive them. The caller must hold an
    /// `Owner`: `let owner = Owner::new(); owner.with(AppCtx::for_tests)`.
    pub fn for_tests() -> (Self, Handles) {
        let (env, handles) = Env::doubles();
        (Self::new(env, Seams::doubles()), handles)
    }

    /// Put the context where `use_context` finds it.
    pub fn provide(self) {
        provide_context(self);
    }

    /// The context of the page, from the current owner or one above it.
    pub fn expect() -> Self {
        expect_context::<Self>()
    }

    pub fn env(&self) -> Env {
        self.env
            .try_get_value()
            .expect("the context was used after the page was torn down")
    }

    /// The elements of the shell.
    ///
    /// # Panics
    ///
    /// In a context built by [`AppCtx::for_tests`], which has no browser behind it. Code that
    /// touches elements runs in the browser tests, not on the host.
    pub fn els(&self) -> Rc<Els> {
        self.env()
            .els
            .expect("this context has no elements: it was built without a browser")
    }

    pub fn http(&self) -> Rc<dyn Http> {
        self.env().http
    }

    pub fn local(&self) -> Rc<dyn Store> {
        self.env().local
    }

    pub fn session(&self) -> Rc<dyn Store> {
        self.env().session
    }

    pub fn clock(&self) -> Rc<dyn Clock> {
        self.env().clock
    }

    pub fn scheduler(&self) -> Rc<dyn Scheduler> {
        self.env().scheduler
    }

    pub fn spawner(&self) -> Rc<dyn Spawner> {
        self.env().spawner
    }

    /// The seams as they stand now.
    pub fn seams(&self) -> Seams {
        self.seams
            .try_get_value()
            .expect("the context was used after the page was torn down")
    }

    /// Register an implementation: `ctx.update_seams(|seams| seams.tabs = Rc::new(my_tabs))`.
    pub fn update_seams(&self, change: impl FnOnce(&mut Seams)) {
        self.seams.update_value(change);
    }

    /// Keep a guard alive until [`AppCtx::dispose`]: a [`aiia_ui_web::events::Listener`], a
    /// timer token, a service that owns timers. Dropping the guard undoes it.
    pub fn keep<T: 'static>(&self, guard: T) {
        self.kept.update_value(|kept| kept.push(Box::new(guard)));
    }

    /// Drop every kept guard, in the order that they were kept, and say how many there were. The
    /// implementations that slices registered go too, since they may own timers. The signals go
    /// when the owner is cleaned up.
    pub fn dispose(&self) -> usize {
        let guards = self
            .kept
            .try_update_value(std::mem::take)
            .unwrap_or_default();
        let count = guards.len();
        // Dropped here, outside the closure, so that a guard may touch the context while it goes.
        drop(guards);
        let registered = self
            .seams
            .try_update_value(|seams| std::mem::replace(seams, Seams::doubles()));
        drop(registered);
        // A read that is still in flight answers after this, and the task that waits for it must
        // not run on a context that is gone. Last, so that a task that a dropped guard started is
        // ended too.
        if let Some(env) = self.env.try_get_value() {
            env.spawner.stop();
        }
        count
    }

    /// Work on the record of a task, which is made empty when the task has none yet.
    pub fn with_task_local<R>(&self, id: &TaskId, work: impl FnOnce(&mut TaskLocal) -> R) -> R {
        self.per_task
            .try_update_value(|records| work(records.entry(id.clone()).or_default()))
            .expect("the context was used after the page was torn down")
    }

    /// `clearTaskLocalState`: forget everything the page kept for a task.
    pub fn clear_task_local(&self, id: &TaskId) {
        self.per_task.update_value(|records| {
            records.remove(id);
        });
    }
}

impl TaskStore for AppCtx {
    fn tasks(&self) -> Vec<Task> {
        self.tasks.get_untracked()
    }

    fn set_tasks(&self, tasks: Vec<Task>) {
        self.tasks.set(tasks);
    }

    fn active(&self) -> Option<TaskId> {
        self.active.get_untracked()
    }

    fn set_active(&self, id: Option<TaskId>) {
        self.active.set(id);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use leptos::reactive::owner::Owner;

    use super::*;

    /// A guard that counts its own drop.
    struct Probe(Rc<Cell<u32>>);

    impl Drop for Probe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    fn with_ctx(work: impl FnOnce(AppCtx, Handles)) {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, handles) = AppCtx::for_tests();
            work(ctx, handles);
        });
        owner.cleanup();
    }

    #[test]
    fn a_new_context_has_the_state_the_page_starts_with() {
        with_ctx(|ctx, _| {
            assert!(ctx.tasks.get_untracked().is_empty());
            assert_eq!(ctx.active.get_untracked(), None);
            assert_eq!(ctx.offset_ms.get_untracked(), 0);
            assert_eq!(ctx.conn.get_untracked(), ConnState::Disconnected);
            assert_eq!(ctx.lang.get_untracked(), Lang::En);
            assert_eq!(ctx.theme.get_untracked(), Theme::Auto);
            assert!(!ctx.snapshot_loaded.get_untracked());
            assert_eq!(ctx.prompts.get_untracked().frontend_countdown, 240);
        });
    }

    #[test]
    fn the_task_store_reads_and_writes_the_signals() {
        with_ctx(|ctx, _| {
            let store: &dyn TaskStore = &ctx;
            store.set_tasks(vec![Task {
                task_id: "t1".into(),
                ..Task::default()
            }]);
            store.set_active(Some(TaskId::from("t1")));
            assert_eq!(ctx.tasks.get_untracked()[0].task_id, "t1");
            assert_eq!(ctx.active.get_untracked(), Some(TaskId::from("t1")));
        });
    }

    #[test]
    fn a_task_record_is_made_on_first_use_and_cleared_in_one_call() {
        with_ctx(|ctx, _| {
            let id = TaskId::from("a");
            ctx.with_task_local(&id, |record| {
                record.text = Some("draft".into());
                record.options_state = Some(vec![true, false]);
            });
            let seen = ctx.with_task_local(&id, |record| record.clone());
            assert_eq!(seen.text.as_deref(), Some("draft"));
            assert_eq!(seen.options_state, Some(vec![true, false]));
            ctx.with_task_local(&TaskId::from("b"), |record| {
                record.text = Some("other".into())
            });
            assert_eq!(ctx.per_task.with_value(|records| records.len()), 2);

            ctx.clear_task_local(&id);
            assert_eq!(ctx.per_task.with_value(|records| records.len()), 1);
            let fresh = ctx.with_task_local(&id, |record| record.clone());
            assert_eq!(fresh, TaskLocal::default());
        });
    }

    #[test]
    fn dispose_drops_every_kept_guard_once_and_in_order() {
        with_ctx(|ctx, _| {
            let drops = Rc::new(Cell::new(0));
            ctx.keep(Probe(Rc::clone(&drops)));
            ctx.keep(Probe(Rc::clone(&drops)));
            ctx.keep(Probe(Rc::clone(&drops)));
            assert_eq!(drops.get(), 0);
            assert_eq!(ctx.dispose(), 3);
            assert_eq!(drops.get(), 3);
            assert_eq!(ctx.dispose(), 0, "a second dispose has nothing left");
            assert_eq!(drops.get(), 3);
        });
    }

    #[test]
    fn a_seam_that_a_slice_registers_is_what_the_next_caller_gets() {
        use crate::seams::doubles::{EchoTranslate, RecordingTabs};
        with_ctx(|ctx, _| {
            let tabs = Rc::new(RecordingTabs::default());
            let handle = Rc::clone(&tabs);
            ctx.update_seams(|seams| seams.tabs = handle);
            ctx.seams().tabs.render();
            assert_eq!(tabs.calls.all(), ["render"]);

            let echo = Rc::new(EchoTranslate::default());
            echo.texts.borrow_mut().insert("a".into(), "A".into());
            ctx.update_seams(|seams| seams.translate = echo);
            assert_eq!(ctx.seams().translate.t("a", None), "A");
        });
    }

    #[test]
    fn the_services_come_from_the_doubles_and_move_with_their_handles() {
        with_ctx(|ctx, handles| {
            assert!(ctx.local().set("k", "v"));
            assert_eq!(handles.local.len(), 1);
            let before = ctx.clock().now_ms();
            handles.advance(1500);
            assert_eq!(ctx.clock().now_ms() - before, 1500.0);
            assert_eq!(handles.scheduler.now(), 1500);
        });
    }

    #[test]
    #[should_panic(expected = "no elements")]
    fn elements_are_not_available_without_a_browser() {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, _) = AppCtx::for_tests();
            let _ = ctx.els();
        });
    }

    #[test]
    fn the_context_can_be_found_through_the_owner() {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, _) = AppCtx::for_tests();
            ctx.provide();
            ctx.lang.set(Lang::ZhTw);
            let found = AppCtx::expect();
            assert_eq!(found.lang.get_untracked(), Lang::ZhTw);
        });
        owner.cleanup();
    }
}
