//! The tab bar and what a click on a tab does.
//!
//! This is slice S3 of the page: `renderTaskTabs`, `createTaskTab`, `switchTask`, the copy of an
//! id or a link, the in-page hint for new tasks and the toast of a Bark test. The decisions are
//! in `aiia_ui_core::task_diff` (which tabs to make, keep or remove) and
//! `aiia_ui_core::switch_lock` (when the live updates may read again). [`view`] draws, [`switch`]
//! runs the timers and requests of a switch, [`copy`] copies, [`hint`] shows the card, and
//! [`init`] binds all of it to the page.

mod bind;
pub mod copy;
pub mod hint;
pub mod switch;
pub mod view;

use std::cell::Cell;
use std::rc::{Rc, Weak};

use aiia_types::TaskStatus;
use aiia_ui_core::task_diff::{
    ACTIVE_RING_STROKE, INACTIVE_RING_STROKE, TabView, TabsMode, tabs_plan,
};
use leptos::prelude::*;
use serde_json::Value;

use crate::app_ctx::AppCtx;
use crate::composer_port;
use crate::deep_link::read_location;
use crate::host::{Host, page_host};
use crate::one_shots::OneShots;
use crate::seams::{Args, Tabs};
use crate::state::{Task, TaskId};

pub use copy::CopyPorts;
pub use hint::{HintView, WebHintView, WebNewTaskHint};
pub use switch::{SwitchPage, Switcher};
pub use view::{Enter, TabLook, TabsView, WebTabsView};

/// How long a tab that leaves stays when no animation ends.
const EXIT_FALLBACK_MS: u32 = 300;
/// The delay between the tabs of a rebuilt bar.
const STAGGER_MS: u32 = 60;
/// The words of the tooltip when the language table has none.
const COPY_HINT_ENGLISH: &str = "Double-click to copy ID \u{b7} Shift+double-click to copy link";
const COPY_HINT_KEY: &str = "page.taskTabCopyHint";

/// The toast of a Bark test stays 4 s, because it is the only sign of the whole test.
const BARK_TEST_TOAST_MS: u32 = 4000;
const BARK_TEST_KEY: &str = "status.barkTestOpened";
const BARK_TEST_ENGLISH: &str = "You opened the Bark test push, and the page loaded fine.";
/// The toast waits for the language table, this often and this many times, then speaks English.
const BARK_WAIT_STEP_MS: u32 = 100;
const BARK_WAIT_STEPS: u32 = 50;

pub struct WebTabs {
    me: Weak<WebTabs>,
    ctx: AppCtx,
    view: Rc<dyn TabsView>,
    host: Rc<dyn Host>,
    switcher: Switcher,
    shots: OneShots,
    copy_ports: CopyPorts,
    /// `barkTestOpenedPending`.
    bark_pending: Cell<bool>,
}

impl WebTabs {
    pub fn new(
        ctx: &AppCtx,
        view: Rc<dyn TabsView>,
        host: Rc<dyn Host>,
        page: Rc<dyn SwitchPage>,
        copy_ports: CopyPorts,
    ) -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            me: me.clone(),
            ctx: *ctx,
            view,
            switcher: Switcher::new(ctx, Rc::clone(&host), page),
            host,
            shots: OneShots::new(ctx),
            copy_ports,
            bark_pending: Cell::new(false),
        })
    }

    /// Say that the address asked for the Bark test toast. The page reads the address once, when
    /// it starts.
    pub fn set_bark_test_pending(&self, pending: bool) {
        self.bark_pending.set(pending);
    }

    /// `isManualSwitching`.
    pub fn is_switching(&self) -> bool {
        self.switcher.is_switching()
    }

    /// `refreshTaskTabTooltips`: after a language switch the tooltips of the labels follow.
    pub fn refresh_tooltips(&self) {
        self.view.set_tooltips(&self.copy_hint());
    }

    /// `taskTabCopyHint`.
    fn copy_hint(&self) -> String {
        let text = self.ctx.seams().translate.t(COPY_HINT_KEY, None);
        if text.is_empty() {
            COPY_HINT_ENGLISH.to_owned()
        } else {
            text
        }
    }

    fn look(&self, tab: &TabView, tasks: &[Task], enter: Enter, hint: &str) -> TabLook {
        let server_active = tasks
            .iter()
            .any(|task| task.task_id == tab.task_id && task.status == TaskStatus::Active);
        let ring_title = tab.ring.as_ref().map_or_else(String::new, |ring| {
            let mut args = Args::new();
            args.insert("seconds".to_owned(), Value::from(ring.remaining));
            self.ctx.seams().translate.t("page.countdown", Some(&args))
        });
        TabLook {
            server_active,
            enter,
            hint_suffix: hint.to_owned(),
            ring_title,
        }
    }

    /// `announceBarkTestOpened`: the toast comes once, when the language table has the words. A
    /// table that does not come within 5 s gets the English words, which is what the old page
    /// did when it found no entry.
    fn announce_bark_test(self: &Rc<Self>, waited: u32) {
        if !self.bark_pending.get() {
            return;
        }
        let seams = self.ctx.seams();
        let text = seams.translate.t(BARK_TEST_KEY, None);
        let known = !text.is_empty() && text != BARK_TEST_KEY;
        if !known && waited < BARK_WAIT_STEPS {
            let me = Weak::clone(&self.me);
            self.shots.after(BARK_WAIT_STEP_MS, move || {
                if let Some(tabs) = me.upgrade() {
                    tabs.announce_bark_test(waited + 1);
                }
            });
            return;
        }
        // The flag goes before the toast is handed over, so a toast that fails does not come twice.
        self.bark_pending.set(false);
        let message = if known {
            text
        } else {
            BARK_TEST_ENGLISH.to_owned()
        };
        seams.status.toast(&message, BARK_TEST_TOAST_MS);
    }
}

impl Tabs for WebTabs {
    fn render(&self) {
        let tasks = self.ctx.tasks.get_untracked();
        let active = self.ctx.active.get_untracked();
        let shown = self.view.shown();
        let host = Rc::clone(&self.host);
        let plan = tabs_plan(
            &tasks,
            &shown,
            &|id| host.countdown(&TaskId::from(id)),
            active.as_ref().map(TaskId::as_str),
        );
        if plan.hide {
            self.view.set_hidden(true);
            return;
        }
        self.view.set_hidden(false);
        let hint = self.copy_hint();
        match plan.mode {
            TabsMode::Keep => {}
            TabsMode::Incremental => {
                for id in &plan.remove {
                    if let Some(handle) = self.view.begin_exit(id) {
                        let view = Rc::clone(&self.view);
                        self.shots
                            .after(EXIT_FALLBACK_MS, move || view.finish_exit(handle));
                    }
                }
                for tab in &plan.create {
                    self.view
                        .append(tab, &self.look(tab, &tasks, Enter::Plain, &hint));
                }
            }
            TabsMode::Rebuild => {
                self.view.empty();
                for (index, tab) in plan.create.iter().enumerate() {
                    let delay = u32::try_from(index)
                        .unwrap_or(u32::MAX)
                        .saturating_mul(STAGGER_MS);
                    self.view
                        .append(tab, &self.look(tab, &tasks, Enter::After(delay), &hint));
                }
            }
        }
        self.view.mark_active(plan.active.as_deref());
        self.view.update_overflow();
    }

    fn ring_colors(&self, old_active: Option<&TaskId>, new_active: Option<&TaskId>) {
        if let Some(old) = old_active {
            self.view
                .set_ring_stroke(old.as_str(), INACTIVE_RING_STROKE);
        }
        if let Some(new) = new_active {
            self.view.set_ring_stroke(new.as_str(), ACTIVE_RING_STROKE);
        }
    }

    fn clear_local(&self, id: &TaskId) {
        self.ctx.clear_task_local(id);
    }

    fn set_active(&self, next: Option<TaskId>) {
        composer_port::set_active_task(&self.ctx, next);
    }

    fn apply_deep_link(&self) {
        if let Some(tabs) = self.me.upgrade() {
            tabs.announce_bark_test(0);
        }
    }

    fn switch(&self, id: &TaskId) {
        self.switcher.switch(id, |previous| {
            self.render();
            self.ring_colors(previous, Some(id));
        });
    }
}

/// Start the tabs and the composer on the page. Called from the registry.
pub fn init(ctx: &AppCtx) {
    let host = page_host(ctx);
    composer_port::init(ctx, Rc::clone(&host));

    let view = WebTabsView::new(ctx.els());
    let tabs = WebTabs::new(
        ctx,
        view.clone(),
        host,
        Rc::new(bind::WebSwitchPage),
        CopyPorts::web(),
    );
    tabs.set_bark_test_pending(read_location().bark_test);
    let hint = Rc::new(WebNewTaskHint::new(ctx, Rc::new(WebHintView::new())));
    ctx.update_seams(|seams| {
        seams.tabs = tabs.clone();
        seams.new_task_hint = hint;
    });
    bind::bind(ctx, &tabs, &view);
    tabs.apply_deep_link();
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use aiia_types::TaskStatus::{Active, Completed, Pending};
    use aiia_ui_core::js::number_to_string;
    use aiia_ui_core::lang::Lang;
    use aiia_ui_core::status::StatusKind;
    use aiia_ui_core::task_diff::ring_offset;
    use aiia_ui_web::clipboard::PendingCopy;
    use leptos::reactive::owner::Owner;

    use super::switch::doubles::RecordingPage;
    use super::view::doubles::FakeTabsView;
    use super::*;
    use crate::app_ctx::Handles;
    use crate::host::doubles::RecordingHost;
    use crate::seams::Translate;
    use crate::seams::doubles::{EchoTranslate, RecordingStatus};

    struct Rig {
        ctx: AppCtx,
        handles: Handles,
        view: Rc<FakeTabsView>,
        host: Rc<RecordingHost>,
        page: Rc<RecordingPage>,
        status: Rc<RecordingStatus>,
        translate: Rc<EchoTranslate>,
        written: Rc<RefCell<Vec<String>>>,
        clipboard_accepts: Rc<Cell<bool>>,
        tabs: Rc<WebTabs>,
    }

    fn with_rig(work: impl FnOnce(Rig)) {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, handles) = AppCtx::for_tests();
            let view = Rc::new(FakeTabsView::default());
            let host = Rc::new(RecordingHost::activating(&ctx));
            let page = Rc::new(RecordingPage::default());
            let status = Rc::new(RecordingStatus::default());
            let translate = Rc::new(EchoTranslate::default());
            ctx.update_seams(|seams| {
                seams.status = status.clone();
                seams.translate = translate.clone();
            });
            let written = Rc::new(RefCell::new(Vec::new()));
            let clipboard_accepts = Rc::new(Cell::new(true));
            let (log, accepts) = (Rc::clone(&written), Rc::clone(&clipboard_accepts));
            let ports = CopyPorts {
                begin: Rc::new(move |text| {
                    log.borrow_mut().push(text.to_owned());
                    PendingCopy::Done(accepts.get())
                }),
                link: Rc::new(|id| {
                    (!id.is_empty()).then(|| format!("https://page.test/?task_id={id}"))
                }),
            };
            let tabs = WebTabs::new(&ctx, view.clone(), host.clone(), page.clone(), ports);
            work(Rig {
                ctx,
                handles,
                view,
                host,
                page,
                status,
                translate,
                written,
                clipboard_accepts,
                tabs,
            });
        });
        owner.cleanup();
    }

    fn task(id: &str, status: aiia_types::TaskStatus) -> Task {
        Task {
            task_id: id.to_owned(),
            status,
            ..Task::default()
        }
    }

    fn show(rig: &Rig, tasks: Vec<Task>, active: Option<&str>) {
        rig.ctx.tasks.set(tasks);
        rig.ctx.active.set(active.map(TaskId::from));
        rig.tabs.render();
    }

    fn settle_animations(rig: &Rig) {
        for id in rig.view.ids() {
            rig.view.animation_end(&id);
        }
    }

    #[test]
    fn a_list_without_an_open_task_hides_the_bar_and_leaves_its_tabs_alone() {
        with_rig(|rig| {
            show(&rig, vec![task("t-a", Active)], Some("t-a"));
            assert!(!rig.view.hidden.get());
            let updates = rig.view.overflow_updates.get();
            show(&rig, vec![task("t-a", Completed)], None);
            assert!(rig.view.hidden.get());
            assert_eq!(rig.view.ids(), ["t-a"]);
            assert_eq!(rig.view.overflow_updates.get(), updates);
            show(&rig, vec![], None);
            assert!(rig.view.hidden.get());
            show(&rig, vec![task("t-b", Active)], Some("t-b"));
            assert!(!rig.view.hidden.get());
        });
    }

    #[test]
    fn a_first_render_builds_every_tab_and_each_comes_in_60_ms_after_the_one_before() {
        with_rig(|rig| {
            let tasks = vec![
                task("t-a", Active),
                task("t-b", Pending),
                task("t-c", Pending),
            ];
            show(&rig, tasks, Some("t-a"));
            let tabs = rig.view.tabs.borrow();
            let delays: Vec<_> = tabs.iter().map(|tab| tab.delay_ms).collect();
            assert_eq!(delays, [Some(0), Some(60), Some(120)]);
            assert!(tabs.iter().all(|tab| tab.has("task-tab-enter")));
            assert!(tabs[0].has("active") && tabs[0].selected && tabs[0].tabindex == 0);
            for tab in &tabs[1..] {
                assert!(!tab.has("active") && !tab.selected && tab.tabindex == -1);
            }
            assert_eq!(rig.view.overflow_updates.get(), 1);
        });
    }

    #[test]
    fn the_task_on_screen_wins_over_the_one_that_the_server_calls_active() {
        with_rig(|rig| {
            show(
                &rig,
                vec![task("t-a", Pending), task("t-b", Active)],
                Some("t-a"),
            );
            let tabs = rig.view.tabs.borrow();
            assert!(tabs[0].has("active") && tabs[0].selected && tabs[0].tabindex == 0);
            assert!(!tabs[1].has("active") && !tabs[1].selected && tabs[1].tabindex == -1);
        });
    }

    #[test]
    fn a_tab_that_goes_stays_until_its_animation_ends_and_the_new_one_comes_in_without_delay() {
        with_rig(|rig| {
            let before = vec![
                task("t-a", Active),
                task("t-b", Pending),
                task("t-c", Pending),
            ];
            show(&rig, before, Some("t-a"));
            settle_animations(&rig);
            let after = vec![
                task("t-a", Active),
                task("t-c", Pending),
                task("t-d", Pending),
            ];
            show(&rig, after, Some("t-a"));
            assert_eq!(rig.view.ids(), ["t-a", "t-b", "t-c", "t-d"]);
            {
                let tabs = rig.view.tabs.borrow();
                assert!(tabs[1].has("task-tab-exit"));
                assert!(tabs[3].has("task-tab-enter") && tabs[3].delay_ms.is_none());
            }
            rig.view.animation_end("t-b");
            assert_eq!(rig.view.ids(), ["t-a", "t-c", "t-d"]);
        });
    }

    #[test]
    fn a_tab_whose_animation_never_ends_is_removed_after_300_ms() {
        with_rig(|rig| {
            show(
                &rig,
                vec![task("t-a", Active), task("t-b", Pending)],
                Some("t-a"),
            );
            settle_animations(&rig);
            show(&rig, vec![task("t-a", Active)], Some("t-a"));
            assert_eq!(rig.view.ids(), ["t-a", "t-b"]);
            rig.handles.advance(299);
            assert_eq!(rig.view.ids(), ["t-a", "t-b"]);
            rig.handles.advance(1);
            assert_eq!(rig.view.ids(), ["t-a"]);
        });
    }

    #[test]
    fn more_than_two_changes_rebuild_the_bar_with_the_stagger() {
        with_rig(|rig| {
            show(
                &rig,
                vec![
                    task("t-a", Active),
                    task("t-b", Pending),
                    task("t-c", Pending),
                ],
                Some("t-a"),
            );
            settle_animations(&rig);
            let new = vec![
                task("t-d", Active),
                task("t-e", Pending),
                task("t-f", Pending),
            ];
            show(&rig, new, Some("t-d"));
            assert_eq!(rig.view.ids(), ["t-d", "t-e", "t-f"]);
            let delays: Vec<_> = rig
                .view
                .tabs
                .borrow()
                .iter()
                .map(|tab| tab.delay_ms)
                .collect();
            assert_eq!(delays, [Some(0), Some(60), Some(120)]);
        });
    }

    #[test]
    fn a_render_that_changes_no_tab_moves_the_marks_and_makes_no_tab() {
        with_rig(|rig| {
            let tasks = vec![task("t-a", Active), task("t-b", Pending)];
            show(&rig, tasks.clone(), Some("t-a"));
            settle_animations(&rig);
            let updates = rig.view.overflow_updates.get();
            show(&rig, tasks, Some("t-b"));
            let tabs = rig.view.tabs.borrow();
            assert!(!tabs[0].has("active") && !tabs[0].selected && tabs[0].tabindex == -1);
            assert!(tabs[1].has("active") && tabs[1].selected && tabs[1].tabindex == 0);
            assert!(tabs.iter().all(|tab| !tab.has("task-tab-enter")));
            assert_eq!(rig.view.overflow_updates.get(), updates + 1);
        });
    }

    #[test]
    fn a_tab_shows_the_label_the_badge_and_a_ring_that_fits_the_task() {
        with_rig(|rig| {
            let mut first = task("session-9", Active);
            first.header_label = Some("  A header label of more than sixteen code points ".into());
            first.iteration_label = Some(" #2 ".into());
            first.auto_resubmit_timeout = Some(240);
            first.remaining_time = Some(120);
            let mut off = task("session-10", Pending);
            off.auto_resubmit_timeout = Some(0);
            let done = task("session-11", Completed);
            show(&rig, vec![first, off, done], Some("session-9"));
            let tabs = rig.view.tabs.borrow();
            assert_eq!(tabs.len(), 2, "a completed task has no tab");
            assert_eq!(tabs[0].label, "A header label o");
            assert_eq!(tabs[0].iteration.as_deref(), Some("#2"));
            let ring = tabs[0].ring.as_ref().expect("the first task counts down");
            assert_eq!(ring.number, "120");
            assert_eq!(ring.stroke, ACTIVE_RING_STROKE);
            assert_eq!(ring.offset, number_to_string(ring_offset(120.0, 240.0)));
            assert_eq!(tabs[1].label, "session 10");
            assert!(tabs[1].ring.is_none(), "a countdown of 0 draws no ring");
        });
    }

    #[test]
    fn the_ring_follows_the_countdown_of_the_page_and_its_title_names_the_seconds() {
        with_rig(|rig| {
            use aiia_ui_core::task_diff::Countdown;

            type Spoken = (String, Option<Args>);

            #[derive(Default)]
            struct Spy(RefCell<Vec<Spoken>>);
            impl Translate for Spy {
                fn lang(&self) -> Lang {
                    Lang::DEFAULT
                }

                fn t(&self, key: &str, args: Option<&Args>) -> String {
                    self.0.borrow_mut().push((key.to_owned(), args.cloned()));
                    key.to_owned()
                }
            }

            let spy = Rc::new(Spy::default());
            rig.ctx.update_seams(|seams| seams.translate = spy.clone());
            rig.host.countdowns.borrow_mut().insert(
                TaskId::from("t-b"),
                Countdown {
                    remaining: 30.0,
                    timeout: 60.0,
                },
            );
            let mut list = vec![task("t-a", Active), task("t-b", Pending)];
            list[0].auto_resubmit_timeout = Some(240);
            list[1].auto_resubmit_timeout = Some(240);
            show(&rig, list, Some("t-a"));
            let tabs = rig.view.tabs.borrow();
            let ring = tabs[1].ring.as_ref().expect("the second task counts down");
            assert_eq!(ring.number, "30");
            assert_eq!(ring.stroke, INACTIVE_RING_STROKE);
            assert_eq!(ring.offset, number_to_string(ring_offset(30.0, 60.0)));
            let asked = spy.0.borrow().iter().any(|(key, args)| {
                key == "page.countdown" && args.as_ref().is_some_and(|a| a["seconds"] == 30.0)
            });
            assert!(asked, "the title asks for the seconds that the ring shows");
        });
    }

    #[test]
    fn a_switch_changes_the_two_ring_colors_and_the_marks() {
        with_rig(|rig| {
            let mut list = vec![task("t-a", Active), task("t-b", Pending)];
            list[0].auto_resubmit_timeout = Some(240);
            list[1].auto_resubmit_timeout = Some(240);
            show(&rig, list, Some("t-a"));
            rig.handles
                .http
                .answer("/api/tasks/t-b/activate", 200, r#"{"success":true}"#);
            rig.tabs.switch(&TaskId::from("t-b"));
            let tabs = rig.view.tabs.borrow();
            assert!(!tabs[0].has("active") && tabs[1].has("active") && tabs[1].tabindex == 0);
            assert_eq!(
                tabs[0].ring.as_ref().map(|r| r.stroke.as_str()),
                Some(INACTIVE_RING_STROKE)
            );
            assert_eq!(
                tabs[1].ring.as_ref().map(|r| r.stroke.as_str()),
                Some(ACTIVE_RING_STROKE)
            );
            assert_eq!(rig.page.events.all(), ["taskSwitchStart t-b"]);
        });
    }

    #[test]
    fn the_tooltips_follow_the_language_and_fall_back_to_english() {
        with_rig(|rig| {
            show(&rig, vec![task("t-a", Active)], Some("t-a"));
            rig.translate.texts.borrow_mut().insert(
                COPY_HINT_KEY.to_owned(),
                "Doppelklick kopiert die ID".to_owned(),
            );
            rig.tabs.refresh_tooltips();
            assert_eq!(
                rig.view.tooltips.borrow().last().map(String::as_str),
                Some("Doppelklick kopiert die ID")
            );
            assert_eq!(
                rig.view.tabs.borrow()[0].title,
                "t-a\nDoppelklick kopiert die ID"
            );
            rig.translate
                .texts
                .borrow_mut()
                .insert(COPY_HINT_KEY.to_owned(), String::new());
            rig.tabs.refresh_tooltips();
            assert_eq!(
                rig.view.tooltips.borrow().last().map(String::as_str),
                Some(COPY_HINT_ENGLISH)
            );
        });
    }

    #[test]
    fn a_double_click_writes_the_id_at_once_and_flashes_and_says_so_after_the_answer() {
        with_rig(|rig| {
            show(&rig, vec![task("t-a", Active)], Some("t-a"));
            rig.tabs.copy_id("t-a");
            assert_eq!(
                *rig.written.borrow(),
                ["t-a"],
                "the write starts inside the click"
            );
            assert!(rig.view.flashes.borrow().is_empty());
            rig.handles.settle();
            assert_eq!(*rig.view.flashes.borrow(), [("t-a".to_owned(), true)]);
            assert_eq!(
                *rig.status.messages.borrow(),
                [("status.copied".to_owned(), StatusKind::Success)]
            );
            assert_eq!(*rig.view.flashing.borrow(), ["t-a"]);
            rig.handles.advance(599);
            assert_eq!(*rig.view.flashing.borrow(), ["t-a"]);
            rig.handles.advance(1);
            assert!(rig.view.flashing.borrow().is_empty());
        });
    }

    #[test]
    fn a_refused_write_flashes_as_a_failure_and_says_so() {
        with_rig(|rig| {
            show(&rig, vec![task("t-a", Active)], Some("t-a"));
            rig.clipboard_accepts.set(false);
            rig.tabs.copy_id("t-a");
            rig.handles.settle();
            assert_eq!(*rig.view.flashes.borrow(), [("t-a".to_owned(), false)]);
            assert_eq!(
                *rig.status.messages.borrow(),
                [("status.copyFailed".to_owned(), StatusKind::Error)]
            );
        });
    }

    #[test]
    fn shift_double_click_writes_the_link_and_a_page_without_a_link_fails_without_a_write() {
        with_rig(|rig| {
            show(&rig, vec![task("t-a", Active)], Some("t-a"));
            rig.tabs.copy_link("t-a");
            rig.handles.settle();
            assert_eq!(*rig.written.borrow(), ["https://page.test/?task_id=t-a"]);
            assert_eq!(rig.status.messages.borrow().len(), 1);
            rig.tabs.copy_link("");
            rig.handles.settle();
            assert_eq!(rig.written.borrow().len(), 1, "no link, no write");
            assert_eq!(
                rig.status.messages.borrow().last(),
                Some(&("status.copyFailed".to_owned(), StatusKind::Error))
            );
        });
    }

    #[test]
    fn an_empty_id_is_never_written_and_counts_as_a_failed_copy() {
        with_rig(|rig| {
            rig.tabs.copy_id("");
            rig.handles.settle();
            assert!(rig.written.borrow().is_empty());
            assert_eq!(
                *rig.status.messages.borrow(),
                [("status.copyFailed".to_owned(), StatusKind::Error)]
            );
        });
    }

    #[test]
    fn an_id_that_no_label_shows_still_gets_its_status_and_no_flash() {
        with_rig(|rig| {
            show(&rig, vec![task("t-a", Active)], Some("t-a"));
            rig.tabs.copy_id("elsewhere");
            rig.handles.settle();
            assert!(rig.view.flashes.borrow().is_empty());
            assert_eq!(rig.status.messages.borrow().len(), 1);
        });
    }

    #[test]
    fn the_bark_toast_comes_once_with_the_words_of_the_language_table() {
        with_rig(|rig| {
            rig.translate
                .texts
                .borrow_mut()
                .insert(BARK_TEST_KEY.to_owned(), "Bark test opened".to_owned());
            rig.tabs.set_bark_test_pending(true);
            rig.tabs.apply_deep_link();
            rig.tabs.apply_deep_link();
            rig.handles.advance(10_000);
            assert_eq!(
                *rig.status.toasts.borrow(),
                [("Bark test opened".to_owned(), 4000)]
            );
        });
    }

    #[test]
    fn the_bark_toast_waits_for_a_language_table_that_is_late() {
        with_rig(|rig| {
            rig.tabs.set_bark_test_pending(true);
            rig.tabs.apply_deep_link();
            rig.handles.advance(1500);
            assert!(rig.status.toasts.borrow().is_empty());
            rig.translate
                .texts
                .borrow_mut()
                .insert(BARK_TEST_KEY.to_owned(), "Bark test opened".to_owned());
            rig.handles.advance(100);
            assert_eq!(
                *rig.status.toasts.borrow(),
                [("Bark test opened".to_owned(), 4000)]
            );
        });
    }

    #[test]
    fn the_bark_toast_speaks_english_when_no_table_comes_in_5_seconds() {
        with_rig(|rig| {
            rig.tabs.set_bark_test_pending(true);
            rig.tabs.apply_deep_link();
            rig.handles.advance(4999);
            assert!(rig.status.toasts.borrow().is_empty());
            rig.handles.advance(1);
            assert_eq!(
                *rig.status.toasts.borrow(),
                [(BARK_TEST_ENGLISH.to_owned(), 4000)]
            );
        });
    }

    #[test]
    fn a_page_that_was_not_opened_from_the_bark_test_shows_no_toast() {
        with_rig(|rig| {
            rig.tabs.apply_deep_link();
            rig.handles.advance(10_000);
            assert!(rig.status.toasts.borrow().is_empty());
        });
    }

    #[test]
    fn clearing_a_task_drops_what_the_page_kept_for_it() {
        with_rig(|rig| {
            let id = TaskId::from("t-a");
            rig.ctx
                .with_task_local(&id, |local| local.text = Some("draft".to_owned()));
            rig.tabs.clear_local(&id);
            assert!(
                rig.ctx
                    .per_task
                    .with_value(|records| !records.contains_key(&id))
            );
        });
    }
}
