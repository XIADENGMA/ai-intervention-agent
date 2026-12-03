//! The tabs, the composer and their hooks on the real driver of the live updates.
//!
//! The other tests of this slice give the tabs a double for `Live`. These start the driver of S2
//! over its fake browser and replace only the seams that this slice owns. A wrong order of calls,
//! or a hook that nobody registered, shows here and nowhere else.

use std::rc::Rc;

use aiia_ui_core::js::number_to_string;
use aiia_ui_core::live::{ChannelSupport, ReadReason};
use aiia_ui_web::clipboard::PendingCopy;
use leptos::prelude::*;
use leptos::reactive::owner::Owner;
use serde_json::{Value, json};

use super::hooks::TabHooks;
use super::switch::doubles::RecordingPage;
use super::view::doubles::FakeTabsView;
use super::{CopyPorts, WebTabs};
use crate::app_ctx::AppCtx;
use crate::composer_port::doubles::FakeComposerView;
use crate::composer_port::{ComposerView, WebComposer};
use crate::seams::{ComposerPort, Tabs};
use crate::state::TaskId;
use crate::tasks_sync::fakes::{Setup, World, list_body, task_json};
use crate::tasks_sync::net::{CONFIG_URL, TASKS_URL};
use crate::unsent_bar::UnsentBar;
use crate::unsent_bar::doubles::FakeUnsentView;

struct Page {
    world: World,
    tabs: Rc<WebTabs>,
    tabs_view: Rc<FakeTabsView>,
    composer: Rc<WebComposer>,
    composer_view: Rc<FakeComposerView>,
    unsent_view: Rc<FakeUnsentView>,
}

fn in_page(work: impl FnOnce()) {
    let owner = Owner::new();
    owner.with(work);
    owner.cleanup();
}

fn two_tasks() -> Vec<Value> {
    vec![
        task_json("t-a", "active", 100),
        task_json("t-b", "pending", 100),
    ]
}

fn details_url(id: &str) -> String {
    format!("/api/tasks/{id}")
}

fn activate_url(id: &str) -> String {
    format!("/api/tasks/{id}/activate")
}

fn details_body(id: &str) -> String {
    json!({
        "success": true,
        "task": {
            "task_id": id,
            "status": "pending",
            "prompt": format!("the whole prompt of {id}"),
            "predefined_options": ["x", "y"],
            "predefined_options_defaults": [false, true],
            "remaining_time": 90,
            "auto_resubmit_timeout": 240
        }
    })
    .to_string()
}

/// A page whose list holds `tasks`, and where the server answers every details and activation
/// request with success. `tweak` may change that before the driver starts. The tabs and the
/// composer are the real ones, and the driver has read the first list when this returns.
fn page(tasks: &[Value], tweak: impl FnOnce(&Setup<'_>)) -> Page {
    let list = list_body(tasks);
    let ids: Vec<String> = tasks
        .iter()
        .map(|task| task["task_id"].as_str().expect("an id").to_owned())
        .collect();
    let world = World::with(|setup| {
        setup.browser.set_channel(ChannelSupport::None);
        setup.http.answer(TASKS_URL, 200, &list);
        setup.http.answer(
            CONFIG_URL,
            200,
            r#"{"has_content": true, "prompt": "Pick one"}"#,
        );
        for id in &ids {
            setup.http.answer(&details_url(id), 200, &details_body(id));
            setup
                .http
                .answer(&activate_url(id), 200, r#"{"success":true}"#);
        }
        tweak(&setup);
    });
    let ctx = world.ctx;
    let composer_view = Rc::new(FakeComposerView::default());
    let unsent_view = Rc::new(FakeUnsentView::default());
    let unsent = Rc::new(UnsentBar::new(
        &ctx,
        unsent_view.clone(),
        composer_view.clone(),
    ));
    let composer = WebComposer::new(&ctx, composer_view.clone(), unsent);
    let tabs_view = Rc::new(FakeTabsView::default());
    let ports = CopyPorts {
        begin: Rc::new(|_| PendingCopy::Done(true)),
        link: Rc::new(|_| None),
    };
    let tabs = WebTabs::new(
        &ctx,
        tabs_view.clone(),
        Rc::new(RecordingPage::default()),
        ports,
    );
    ctx.update_seams(|seams| {
        seams.composer = composer.clone();
        seams.tabs = tabs.clone();
    });
    ctx.seams().hooks.add(Rc::new(TabHooks::new(&ctx)));
    world.settle();
    world.advance(1);
    Page {
        world,
        tabs,
        tabs_view,
        composer,
        composer_view,
        unsent_view,
    }
}

fn active(ctx: &AppCtx) -> Option<String> {
    ctx.active.get_untracked().map(|id| id.to_string())
}

fn parked_text(ctx: &AppCtx, id: &str) -> Option<String> {
    ctx.per_task.with_value(|records| {
        records
            .get(&TaskId::from(id))
            .and_then(|local| local.text.clone())
    })
}

fn type_into_box(page: &Page, text: &str) {
    page.composer_view.set_text(text);
    page.composer.on_text_input();
}

fn switch_to(page: &Page, id: &str) {
    page.tabs.switch(&TaskId::from(id));
    page.world.settle();
}

fn tab_is_active(page: &Page, id: &str) -> bool {
    page.tabs_view
        .tabs
        .borrow()
        .iter()
        .any(|tab| tab.id == id && tab.has("active"))
}

#[test]
fn the_first_list_makes_a_task_active_and_draws_a_tab_for_each() {
    in_page(|| {
        let page = page(&two_tasks(), |_| {});
        assert_eq!(active(&page.world.ctx).as_deref(), Some("t-a"));
        assert_eq!(page.tabs_view.ids(), ["t-a", "t-b"]);
        assert!(tab_is_active(&page, "t-a"));
        assert!(!tab_is_active(&page, "t-b"));
    });
}

#[test]
fn the_ring_of_a_tab_shows_the_time_that_the_driver_counts_for_its_task() {
    in_page(|| {
        let page = page(&two_tasks(), |_| {});
        let counted = page
            .world
            .ctx
            .seams()
            .live
            .countdown(&TaskId::from("t-b"))
            .expect("the driver counts down the second task");
        let tabs = page.tabs_view.tabs.borrow();
        let ring = tabs[1].ring.as_ref().expect("a ring on the second tab");
        assert_eq!(ring.number, number_to_string(counted.remaining.ceil()));
        assert_eq!(ring.number, "100");
    });
}

#[test]
fn a_switch_parks_the_box_of_the_task_it_leaves_and_loads_the_one_it_goes_to() {
    in_page(|| {
        let page = page(&two_tasks(), |_| {});
        let ctx = page.world.ctx;
        type_into_box(&page, "typed in a");

        switch_to(&page, "t-b");
        assert_eq!(active(&ctx).as_deref(), Some("t-b"));
        assert_eq!(page.composer_view.text(), "");
        assert_eq!(parked_text(&ctx, "t-a").as_deref(), Some("typed in a"));
        assert!(tab_is_active(&page, "t-b"));
        assert_eq!(page.world.http().count(&activate_url("t-b")), 1);
        assert_eq!(page.world.http().count(&details_url("t-b")), 1);

        page.world.advance(300);
        switch_to(&page, "t-a");
        assert_eq!(active(&ctx).as_deref(), Some("t-a"));
        assert_eq!(page.composer_view.text(), "typed in a");
    });
}

#[test]
fn a_switch_shows_the_cached_prompt_first_and_the_details_when_they_come() {
    in_page(|| {
        let page = page(&two_tasks(), |_| {});
        page.world.http().hold(&details_url("t-b"));
        let before = page.world.hook_calls().len();
        switch_to(&page, "t-b");
        let early: Vec<String> = page.world.hook_calls().split_off(before);
        assert_eq!(early, ["show_cached t-b", "show_remembered_options"]);

        page.world.http().release(&details_url("t-b"));
        page.world.settle();
        let late: Vec<String> = page.world.hook_calls().split_off(before + early.len());
        // `loadTaskDetails` ends with `maybeApplyPendingInputFocus`.
        assert_eq!(
            late,
            [
                "show_details t-b the whole prompt of t-b",
                "apply_pending_focus"
            ]
        );
    });
}

#[test]
fn a_read_that_comes_during_a_switch_waits_for_the_end_of_its_lock() {
    in_page(|| {
        let page = page(&two_tasks(), |_| {});
        let live = page.world.ctx.seams().live;
        page.world.http().hold(&activate_url("t-b"));
        switch_to(&page, "t-b");
        assert!(live.is_switching());

        let before = page.world.http().count(TASKS_URL);
        live.read(ReadReason::Poll);
        page.world.settle();
        assert_eq!(page.world.http().count(TASKS_URL), before);

        page.world.http().release(&activate_url("t-b"));
        page.world.settle();
        page.world.advance(200);
        assert!(!live.is_switching());
        assert_eq!(page.world.http().count(TASKS_URL), before + 1);
    });
}

#[test]
fn an_activation_that_the_server_refuses_reads_the_list_after_250_ms() {
    in_page(|| {
        let page = page(&two_tasks(), |setup| {
            setup
                .http
                .answer(&activate_url("t-b"), 200, r#"{"success":false}"#);
        });
        switch_to(&page, "t-b");
        let before = page.world.http().count(TASKS_URL);
        page.world.advance(249);
        assert_eq!(page.world.http().count(TASKS_URL), before);
        page.world.advance(1);
        assert_eq!(page.world.http().count(TASKS_URL), before + 1);
    });
}

#[test]
fn a_task_that_leaves_the_list_offers_its_parked_text_before_its_record_is_dropped() {
    in_page(|| {
        let page = page(&two_tasks(), |_| {});
        let ctx = page.world.ctx;
        type_into_box(&page, "my unsent words");
        switch_to(&page, "t-b");
        page.world.advance(300);
        assert_eq!(parked_text(&ctx, "t-a").as_deref(), Some("my unsent words"));

        page.world.http().answer(
            TASKS_URL,
            200,
            &list_body(&[task_json("t-b", "active", 100)]),
        );
        ctx.seams().live.read(ReadReason::Manual);
        page.world.settle();

        assert_eq!(
            page.unsent_view.preview.borrow().as_deref(),
            Some("my unsent words")
        );
        let kept = ctx
            .per_task
            .with_value(|records| records.contains_key(&TaskId::from("t-a")));
        assert!(!kept, "the record of the task that left is dropped after");
    });
}

#[test]
fn the_focus_that_a_submit_asked_for_is_given_when_the_details_of_the_next_task_are_in() {
    in_page(|| {
        let page = page(&two_tasks(), |_| {});
        let given = page.composer_view.focused.get();
        page.composer.request_focus();
        page.world.http().hold(&details_url("t-b"));
        switch_to(&page, "t-b");
        assert_eq!(page.composer_view.focused.get(), given);

        page.world.http().release(&details_url("t-b"));
        page.world.settle();
        assert_eq!(page.composer_view.focused.get(), given + 1);
    });
}

#[test]
fn a_link_to_a_task_switches_to_it_through_the_tabs() {
    in_page(|| {
        let page = page(&two_tasks(), |setup| {
            setup.browser.set_param("task_id", "t-b");
        });
        assert_eq!(active(&page.world.ctx).as_deref(), Some("t-b"));
        assert!(tab_is_active(&page, "t-b"));
        assert_eq!(page.world.http().count(&activate_url("t-b")), 1);
    });
}
