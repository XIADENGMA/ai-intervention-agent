//! The driver against doubles: the page, the browser and the network are fakes, and time is moved
//! by hand. Each test follows one of the behaviors that the parity checklist names.
//!
//! Most tests use a tab without a channel, so that its own stream is the one that counts. That tab
//! opens its stream twice at start-up, as the old page does: the first list starts the poll, and
//! the start of multi-task support then starts it again, which closes the stream and opens
//! another.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use aiia_ui_core::live::{ChannelSupport, PageEvent};
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::http::{Body, HttpError, Method};
use aiia_ui_web::storage::Store;
use leptos::prelude::{GetUntracked, WithValue};
use leptos::reactive::owner::Owner;
use serde_json::json;

use crate::app_ctx::AppCtx;
use crate::seams::{BoardHooks, Tabs};
use crate::state::{ConnState, TaskId};
use crate::tasks_sync::browser::{PageNotice, SourceEvent};
use crate::tasks_sync::fakes::{Bus, START_MS, World, advance_all, list_body, task_json};
use crate::tasks_sync::net::{CONFIG_URL, PROMPTS_URL, TASKS_URL};
use crate::tasks_sync::page::{Page, Part};

/// Run `work` inside the owner that the signals of the context need.
fn in_page(work: impl FnOnce()) {
    let owner = Owner::new();
    owner.with(work);
    owner.cleanup();
}

fn urls(world: &World) -> Vec<String> {
    world
        .http()
        .requests()
        .iter()
        .map(|request| request.url.clone())
        .collect()
}

/// A tab with no channel and a config that says a task waits. Start-up is done: the config, the
/// first list and the first poll.
fn direct() -> World {
    let world = World::with(|setup| {
        setup.browser.set_channel(ChannelSupport::None);
        setup.http.answer(
            CONFIG_URL,
            200,
            r#"{"has_content": true, "prompt": "Pick one", "predefined_options": ["a", "b"], "predefined_options_defaults": [true, false]}"#,
        );
    });
    world.settle();
    world.advance(1);
    world
}

/// A tab whose first list holds these tasks.
fn with_tasks(tasks: &[serde_json::Value]) -> World {
    let list = list_body(tasks);
    let world = World::with(|setup| {
        setup.browser.set_channel(ChannelSupport::None);
        setup.http.answer(TASKS_URL, 200, &list);
        setup.http.answer(
            CONFIG_URL,
            200,
            r#"{"has_content": true, "prompt": "Pick one"}"#,
        );
    });
    world.settle();
    world.advance(1);
    world
}

/// A tab with no stream at all, so that only the poll reads.
fn polling_only() -> World {
    let world = World::with(|setup| {
        setup.browser.set_channel(ChannelSupport::None);
        setup.browser.set_event_source(false);
    });
    world.settle();
    world.advance(1);
    world
}

fn answer_list(world: &World, tasks: &[serde_json::Value]) {
    world.http().answer(TASKS_URL, 200, &list_body(tasks));
}

fn read_now(world: &World) {
    world
        .ctx
        .seams()
        .live
        .read(aiia_ui_core::live::ReadReason::Manual);
    world.settle();
}

fn is_pending(future: &mut crate::seams::LocalFuture<()>) -> bool {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    future.as_mut().poll(&mut context).is_pending()
}

mod boot {
    use super::*;
    #[test]
    fn the_config_goes_first_then_the_prompts_then_the_prompts_and_the_list_together() {
        in_page(|| {
            let world = World::alone();
            world.settle();
            assert_eq!(
                urls(&world),
                [CONFIG_URL, PROMPTS_URL, PROMPTS_URL, TASKS_URL]
            );
        });
    }

    #[test]
    fn an_empty_config_shows_the_waiting_card() {
        in_page(|| {
            let world = World::alone();
            world.settle();
            assert_eq!(world.page.display(Part::NoContent), "flex");
            assert_eq!(world.page.display(Part::Content), "none");
            assert!(world.page.no_content_mode());
            assert!(world.page.tabs_hidden());
            assert_eq!(world.page.display(Part::NoContentButtons), "block");
            assert_eq!(world.page.enabled(), 0);
        });
    }

    #[test]
    fn a_config_with_content_shows_the_task_page_and_its_prompt() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            assert_eq!(world.page.display(Part::Content), "block");
            assert_eq!(world.page.display(Part::NoContent), "none");
            assert!(!world.page.no_content_mode());
            assert_eq!(world.page.prompts(), ["Pick one"]);
            assert_eq!(world.page.enabled(), 1);
            assert!(world.hook_calls().contains(&"leave_closed_card".to_owned()));
        });
    }

    #[test]
    fn the_options_of_the_config_go_to_the_hooks() {
        in_page(|| {
            let world = direct();
            assert!(world.hook_calls().contains(&"show_options 2 2".to_owned()));
        });
    }

    #[test]
    fn a_config_with_null_option_lists_loads_like_one_without_options() {
        in_page(|| {
            // The oracle answers `null` for the options of a task made without any.
            let list = list_body(&[task_json("t1", "active", 100)]);
            let world = World::with(|setup| {
                setup.browser.set_channel(ChannelSupport::None);
                setup.http.answer(TASKS_URL, 200, &list);
                setup.http.answer(
                    CONFIG_URL,
                    200,
                    r#"{"has_content": true, "prompt": "Pick one", "predefined_options": null, "predefined_options_defaults": null}"#,
                );
            });
            world.settle();
            world.advance(1);
            assert_eq!(world.page.display(Part::Content), "block");
            assert_eq!(world.page.prompts(), ["Pick one"]);
            assert!(world.browser.warnings().is_empty());
            assert!(world.status.messages.borrow().is_empty());
            assert!(world.hook_calls().contains(&"show_options 0 0".to_owned()));
        });
    }

    #[test]
    fn the_waiting_buttons_stay_hidden_while_the_closed_card_is_up() {
        in_page(|| {
            let world = World::with(|_| {});
            world.hooks.closed_card.set(true);
            world.settle();
            assert_eq!(world.page.display(Part::NoContent), "flex");
            assert_eq!(world.page.display(Part::NoContentButtons), "");
        });
    }

    #[test]
    fn the_prompts_fill_the_context_and_the_path_of_the_config_file() {
        in_page(|| {
            let world = World::alone();
            world.settle();
            assert_eq!(world.ctx.prompts.get_untracked().frontend_countdown, 120);
            assert_eq!(
                world.page.config_path().as_deref(),
                Some("/home/me/config.toml")
            );
        });
    }

    #[test]
    fn prompts_that_the_server_refuses_leave_the_defaults() {
        in_page(|| {
            let world = World::with(|setup| {
                setup
                    .http
                    .answer(PROMPTS_URL, 200, r#"{"status": "error", "message": "no"}"#);
            });
            world.settle();
            assert_eq!(world.ctx.prompts.get_untracked().frontend_countdown, 240);
            assert_eq!(world.page.config_path(), None);
        });
    }

    #[test]
    fn a_failed_config_load_says_so_and_the_list_waits_three_seconds() {
        in_page(|| {
            let world = World::with(|setup| {
                setup.http.fail(
                    CONFIG_URL,
                    HttpError::Network {
                        url: CONFIG_URL.to_owned(),
                        reason: "down".to_owned(),
                    },
                );
            });
            world.settle();
            assert_eq!(
                world.status.messages.borrow().as_slice(),
                [("status.loadFailed".to_owned(), StatusKind::Error)]
            );
            assert!(world.browser.warnings()[0].starts_with("Config load failed"));
            assert_eq!(world.http().count(TASKS_URL), 0);
            world.advance(2999);
            assert_eq!(world.http().count(TASKS_URL), 0);
            world.advance(1);
            assert_eq!(world.http().count(TASKS_URL), 1);
        });
    }

    #[test]
    fn the_poll_and_the_health_check_start_after_the_first_list() {
        in_page(|| {
            let world = World::alone();
            world.settle();
            let state = world.driver.live_state();
            assert!(state.timers.poll);
            assert!(state.timers.health_check);
            assert!(state.listeners_installed);
            assert_eq!(
                world.browser.listening().len(),
                4,
                "visibility, unload, online and pageshow"
            );
        });
    }

    #[test]
    fn the_visibility_listener_is_there_before_anything_is_read() {
        in_page(|| {
            let world = World::alone();
            assert_eq!(world.browser.listening(), [PageEvent::VisibilityChange]);
        });
    }

    #[test]
    fn the_channel_is_probed_once_at_the_start() {
        in_page(|| {
            let world = World::alone();
            world.settle();
            assert_eq!(world.browser.probes(), 1);
        });
    }

    #[test]
    fn a_link_to_a_task_switches_to_it_once_the_list_is_in() {
        in_page(|| {
            let list = list_body(&[
                task_json("t1", "active", 100),
                task_json("t2", "pending", 100),
            ]);
            let world = World::with(|setup| {
                setup.browser.set_channel(ChannelSupport::None);
                setup.browser.set_param("task_id", "t2");
                setup.http.answer(TASKS_URL, 200, &list);
            });
            world.settle();
            assert!(!world.hook_calls().contains(&"switch_task t2".to_owned()));
            world.advance(1);
            assert!(world.hook_calls().contains(&"switch_task t2".to_owned()));
            world.advance(5000);
            let switches = world
                .hook_calls()
                .iter()
                .filter(|call| call.starts_with("switch_task"))
                .count();
            assert_eq!(switches, 1, "the link is followed once");
        });
    }

    #[test]
    fn a_link_to_a_task_that_is_not_in_the_list_is_kept_for_later() {
        in_page(|| {
            let world = World::with(|setup| {
                setup.browser.set_channel(ChannelSupport::None);
                setup.browser.set_param("task_id", "t9");
            });
            world.settle();
            world.advance(1);
            assert!(
                !world
                    .hook_calls()
                    .iter()
                    .any(|call| call.starts_with("switch_task"))
            );
            answer_list(
                &world,
                &[
                    task_json("t1", "active", 100),
                    task_json("t9", "pending", 100),
                ],
            );
            read_now(&world);
            world.advance(1);
            assert!(world.hook_calls().contains(&"switch_task t9".to_owned()));
        });
    }

    #[test]
    fn a_channel_that_the_browser_refuses_is_reported_and_the_page_carries_on() {
        in_page(|| {
            let world = World::with(|setup| setup.browser.refuse_channel(true));
            world.settle();
            assert!(
                world.browser.warnings()[0]
                    .starts_with("The channel to the other tabs could not be opened")
            );
            world.advance(1000);
            assert!(world.driver.live_state().timers.poll);
        });
    }
}

mod stream {
    use super::*;

    #[test]
    fn a_tab_that_is_alone_leads_after_the_election_and_opens_one_stream() {
        in_page(|| {
            let world = World::alone();
            world.settle();
            assert!(world.browser.opened().is_empty());
            world.advance(159);
            assert!(world.browser.opened().is_empty());
            world.advance(1);
            assert_eq!(world.browser.opened(), ["/api/events"]);
            assert_eq!(
                world.browser.names_of(0),
                ["task_changed", "config_changed", "gap_warning", "heartbeat"]
            );
        });
    }

    #[test]
    fn a_tab_without_a_channel_opens_its_stream_twice_at_start_like_the_old_page() {
        in_page(|| {
            let world = direct();
            assert_eq!(world.browser.opened(), ["/api/events", "/api/events"]);
            assert!(!world.browser.is_open(0));
            assert!(world.browser.is_open(1));
            assert_eq!(world.browser.open_count(), 1);
        });
    }

    #[test]
    fn a_page_without_event_source_never_opens_a_stream() {
        in_page(|| {
            let world = polling_only();
            world.advance(5000);
            assert!(world.browser.opened().is_empty());
            assert!(world.driver.live_state().timers.poll);
        });
    }

    #[test]
    fn a_channel_that_will_not_open_leaves_the_tab_with_its_own_stream() {
        in_page(|| {
            let world = World::with(|setup| setup.browser.set_channel(ChannelSupport::Broken));
            world.settle();
            assert_eq!(world.browser.open_count(), 1);
            assert!(!world.driver.live_state().channel);
        });
    }

    #[test]
    fn the_pill_says_connected_when_the_stream_opens() {
        in_page(|| {
            let world = direct();
            world.browser.emit_last(SourceEvent::Open);
            let pill = world.page.last_pill().expect("the pill was written");
            assert_eq!(pill.state, "connected");
            assert_eq!(pill.words, "Live");
            assert_eq!(world.ctx.conn.get_untracked(), ConnState::Connected);
            assert!(world.driver.live_state().sse_connected);
        });
    }

    #[test]
    fn the_pill_is_translated_when_the_language_has_the_words() {
        in_page(|| {
            let world = direct();
            world
                .translate
                .texts
                .borrow_mut()
                .insert("page.sseStatus.label".to_owned(), "实时".to_owned());
            world.browser.emit_last(SourceEvent::Open);
            assert_eq!(world.page.last_pill().expect("a pill").words, "实时");
        });
    }

    #[test]
    fn a_failed_stream_shows_reconnecting_and_opens_again_after_one_second() {
        in_page(|| {
            let world = direct();
            world.browser.emit_last(SourceEvent::Open);
            let before = world.browser.opened().len();
            world.browser.emit_last(SourceEvent::Error);
            let pill = world.page.last_pill().expect("the pill was written");
            assert_eq!(pill.state, "reconnecting");
            assert_eq!(world.ctx.conn.get_untracked(), ConnState::Reconnecting);
            world.settle();
            assert_eq!(world.browser.open_count(), 0, "the failed stream is closed");
            world.advance(999);
            assert_eq!(world.browser.opened().len(), before);
            world.advance(1);
            assert_eq!(world.browser.opened().len(), before + 1);
            assert_eq!(world.browser.open_count(), 1);
        });
    }

    #[test]
    fn the_delay_doubles_to_five_seconds_while_the_server_stays_down() {
        in_page(|| {
            let world = direct();
            let mut waits = Vec::new();
            for _ in 0..5 {
                let before = world.browser.opened().len();
                world.browser.emit_last(SourceEvent::Error);
                let mut waited = 0;
                while world.browser.opened().len() == before {
                    world.advance(100);
                    waited += 100;
                    assert!(waited <= 6000, "no new stream after {waited} ms");
                }
                waits.push(waited);
            }
            assert_eq!(waits, [1000, 2000, 4000, 5000, 5000]);
        });
    }

    #[test]
    fn a_stream_that_keeps_failing_ends_with_the_pill_offline() {
        in_page(|| {
            let world = direct();
            for _ in 0..4 {
                world.browser.emit_last(SourceEvent::Error);
                world.advance(5000);
            }
            let states: Vec<&str> = world.page.pills().iter().map(|pill| pill.state).collect();
            assert_eq!(
                states
                    .iter()
                    .rev()
                    .take(4)
                    .rev()
                    .copied()
                    .collect::<Vec<_>>(),
                [
                    "reconnecting",
                    "reconnecting",
                    "reconnecting",
                    "disconnected"
                ]
            );
            assert_eq!(world.page.last_pill().expect("a pill").words, "Offline");
        });
    }

    #[test]
    fn the_stream_that_fails_is_not_dropped_while_its_own_callback_runs() {
        in_page(|| {
            let world = direct();
            let index = world.browser.newest().expect("a stream");
            world.browser.emit_last(SourceEvent::Error);
            assert!(
                world.browser.is_open(index),
                "the guard waits in the graveyard until the callback has returned"
            );
            world.settle();
            assert!(!world.browser.is_open(index));
        });
    }

    #[test]
    fn a_full_read_follows_every_open_of_the_stream() {
        in_page(|| {
            let world = direct();
            let before = world.http().count(TASKS_URL);
            world.browser.emit_last(SourceEvent::Open);
            world.advance(80);
            assert_eq!(world.http().count(TASKS_URL), before + 1);
            // A failed stream also brings the poll forward, which reads at once.
            world.browser.emit_last(SourceEvent::Error);
            world.advance(1);
            assert_eq!(world.http().count(TASKS_URL), before + 2);
            world.advance(999);
            world.browser.emit_last(SourceEvent::Open);
            world.advance(80);
            assert_eq!(world.http().count(TASKS_URL), before + 3);
        });
    }

    #[test]
    fn a_task_change_is_read_after_eighty_milliseconds() {
        in_page(|| {
            let world = direct();
            world.browser.emit_last(SourceEvent::Open);
            world.advance(80);
            let before = world.http().count(TASKS_URL);
            world.browser.message_last("task_changed", "{}", "7");
            world.advance(79);
            assert_eq!(world.http().count(TASKS_URL), before);
            world.advance(1);
            assert_eq!(world.http().count(TASKS_URL), before + 1);
        });
    }

    #[test]
    fn two_task_changes_inside_the_wait_make_one_read() {
        in_page(|| {
            let world = direct();
            world.browser.emit_last(SourceEvent::Open);
            world.advance(80);
            let before = world.http().count(TASKS_URL);
            world.browser.message_last("task_changed", "{}", "7");
            world.advance(40);
            world.browser.message_last("task_changed", "{}", "8");
            world.advance(200);
            assert_eq!(world.http().count(TASKS_URL), before + 1);
        });
    }

    #[test]
    fn a_gap_warning_is_read_at_the_next_turn_of_the_loop() {
        in_page(|| {
            let world = direct();
            world.browser.emit_last(SourceEvent::Open);
            world.advance(80);
            let before = world.http().count(TASKS_URL);
            world.browser.message_last("gap_warning", "{}", "");
            world.advance(1);
            assert_eq!(world.http().count(TASKS_URL), before + 1);
        });
    }

    #[test]
    fn a_heartbeat_reads_nothing() {
        in_page(|| {
            let world = direct();
            world.browser.emit_last(SourceEvent::Open);
            world.advance(80);
            let before = world.http().count(TASKS_URL);
            world.browser.message_last("heartbeat", "{}", "");
            world.advance(500);
            assert_eq!(world.http().count(TASKS_URL), before);
        });
    }

    #[test]
    fn the_id_of_the_last_event_goes_into_the_next_stream_address() {
        in_page(|| {
            let world = direct();
            world.browser.emit_last(SourceEvent::Open);
            world.browser.message_last("task_changed", "{}", "41");
            world.browser.emit_last(SourceEvent::Error);
            world.advance(1000);
            assert_eq!(
                world.browser.opened().last().map(String::as_str),
                Some("/api/events?last_event_id=41")
            );
        });
    }

    #[test]
    fn a_changed_config_shows_the_hint_of_the_server_for_1800_milliseconds() {
        in_page(|| {
            let world = direct();
            world.browser.emit_last(SourceEvent::Open);
            world
                .browser
                .message_last("config_changed", r#"{"hint": "from the server"}"#, "");
            assert_eq!(
                world.status.toasts.borrow().as_slice(),
                [("from the server".to_owned(), 1800)]
            );
        });
    }

    #[test]
    fn a_changed_config_shows_the_translated_words_when_the_language_has_them() {
        in_page(|| {
            let world = direct();
            world.translate.texts.borrow_mut().insert(
                "status.configChangedReload".to_owned(),
                "配置已变更".to_owned(),
            );
            world.browser.emit_last(SourceEvent::Open);
            world
                .browser
                .message_last("config_changed", r#"{"hint": "from the server"}"#, "");
            assert_eq!(
                world.status.toasts.borrow().as_slice(),
                [("配置已变更".to_owned(), 1800)]
            );
        });
    }

    #[test]
    fn no_toast_comes_within_five_seconds_of_the_save_of_this_page() {
        in_page(|| {
            let world = direct();
            world.browser.emit_last(SourceEvent::Open);
            world.ctx.seams().live.suppress_config_echo(None);
            world.browser.message_last("config_changed", "{}", "");
            assert!(world.status.toasts.borrow().is_empty());
            world.advance(4999);
            world.browser.message_last("config_changed", "{}", "");
            assert!(world.status.toasts.borrow().is_empty());
            world.advance(1);
            world.browser.message_last("config_changed", "{}", "");
            assert_eq!(world.status.toasts.borrow().len(), 1);
        });
    }

    #[test]
    fn a_stream_that_the_browser_refuses_is_retried_like_one_that_failed() {
        in_page(|| {
            let world = World::with(|setup| {
                setup.browser.set_channel(ChannelSupport::None);
                setup.browser.refuse_sources(true);
            });
            world.settle();
            assert!(world.browser.warnings()[0].starts_with("The task stream could not be opened"));
            assert_eq!(
                world.page.last_pill().map(|pill| pill.state),
                Some("reconnecting")
            );
            world.browser.refuse_sources(false);
            // The second refusal, at the restart of the poll, doubled the delay.
            world.advance(1999);
            assert_eq!(world.browser.open_count(), 0);
            world.advance(1);
            assert_eq!(world.browser.open_count(), 1);
        });
    }

    #[test]
    fn a_stream_that_was_closed_delivers_nothing_to_the_driver() {
        in_page(|| {
            let world = direct();
            let old = 0;
            assert!(!world.browser.is_open(old));
            let before = world.http().count(TASKS_URL);
            world.browser.message(old, "gap_warning", "{}", "");
            world.settle();
            assert_eq!(world.http().count(TASKS_URL), before);
        });
    }
}

mod polling {
    use super::*;

    #[test]
    fn a_list_that_arrives_fills_the_context() {
        in_page(|| {
            let world = with_tasks(&[
                task_json("t1", "active", 100),
                task_json("t2", "pending", 200),
            ]);
            assert_eq!(world.task_ids(), ["t1", "t2"]);
            assert_eq!(
                world.ctx.active.get_untracked().map(|id| id.to_string()),
                Some("t1".to_owned())
            );
            assert!(world.ctx.snapshot_loaded.get_untracked());
        });
    }

    #[test]
    fn the_server_clock_sets_the_offset_of_the_context() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            // The server says 1000 s. The second list came one millisecond after the start.
            assert_eq!(
                world.ctx.offset_ms.get_untracked(),
                1_000_000 - (START_MS as i64 + 1)
            );
        });
    }

    #[test]
    fn the_poll_repeats_every_two_seconds_without_a_stream() {
        in_page(|| {
            let world = polling_only();
            let before = world.http().count(TASKS_URL);
            world.advance(1999);
            assert_eq!(world.http().count(TASKS_URL), before);
            world.advance(1);
            assert_eq!(world.http().count(TASKS_URL), before + 1);
            world.advance(2000);
            assert_eq!(world.http().count(TASKS_URL), before + 2);
        });
    }

    #[test]
    fn a_failing_server_slows_the_poll_down_by_seventy_percent_to_thirty_seconds() {
        in_page(|| {
            let world = polling_only();
            world.go_offline(TASKS_URL);
            let mut times = Vec::new();
            let mut last = world.http().count(TASKS_URL);
            for elapsed in 1..=140_000_u32 {
                world.advance(1);
                let now = world.http().count(TASKS_URL);
                if now > last {
                    times.push(elapsed);
                    last = now;
                }
            }
            let gaps: Vec<u32> = times.windows(2).map(|pair| pair[1] - pair[0]).collect();
            assert_eq!(
                gaps[..7],
                [3400, 5780, 9826, 16_704, 28_397, 30_000, 30_000],
                "gaps: {gaps:?}"
            );
        });
    }

    #[test]
    fn a_poll_that_starts_again_over_a_read_in_flight_waits_as_after_a_failed_read() {
        in_page(|| {
            let world = polling_only();
            world.http().hold(TASKS_URL);
            world.advance(2000);
            let started = world.http().count(TASKS_URL);
            // `online` starts the poll again while that read is in flight. The old page sets the
            // new timer, and then the aborted read ends with `false`, grows the delay and sets
            // the timer again. So no read follows at once.
            world.browser.fire(PageNotice::Online);
            world.settle();
            world.advance(1);
            assert_eq!(world.http().count(TASKS_URL), started);
            world.advance(3398);
            assert_eq!(world.http().count(TASKS_URL), started);
            world.advance(1);
            assert_eq!(world.http().count(TASKS_URL), started + 1);
        });
    }

    #[test]
    fn the_jitter_comes_from_the_random_number_of_the_browser() {
        in_page(|| {
            let world = World::with(|setup| {
                setup.browser.set_channel(ChannelSupport::None);
                setup.browser.set_event_source(false);
                // The client id, the first list, the first poll, then the failing poll.
                setup.browser.script_random(&[0.0, 0.0, 0.0, 0.5]);
            });
            world.settle();
            world.advance(1);
            world.go_offline(TASKS_URL);
            world.advance(2000);
            let failed = world.http().count(TASKS_URL);
            world.advance(3569);
            assert_eq!(world.http().count(TASKS_URL), failed);
            world.advance(1);
            assert_eq!(world.http().count(TASKS_URL), failed + 1);
        });
    }

    #[test]
    fn a_good_read_after_the_outage_brings_the_poll_back_to_two_seconds() {
        in_page(|| {
            let world = polling_only();
            world.go_offline(TASKS_URL);
            world.advance(2000 + 3400);
            answer_list(&world, &[]);
            world.advance(5780);
            let good = world.http().count(TASKS_URL);
            world.advance(1999);
            assert_eq!(world.http().count(TASKS_URL), good);
            world.advance(1);
            assert_eq!(world.http().count(TASKS_URL), good + 1);
        });
    }

    #[test]
    fn a_hidden_tab_does_not_poll_and_a_shown_one_opens_a_stream_and_reads() {
        in_page(|| {
            let world = direct();
            world.browser.fire(PageNotice::Visibility { hidden: true });
            world.settle();
            let before = world.http().count(TASKS_URL);
            let streams = world.browser.opened().len();
            world.advance(10_000);
            assert_eq!(world.http().count(TASKS_URL), before);
            assert_eq!(
                world.browser.open_count(),
                1,
                "the stream stays while hidden"
            );
            world.browser.fire(PageNotice::Visibility { hidden: false });
            world.advance(1);
            assert_eq!(world.http().count(TASKS_URL), before + 1);
            assert_eq!(world.browser.opened().len(), streams + 1);
        });
    }

    #[test]
    fn a_hidden_tab_still_reads_what_the_stream_announces() {
        in_page(|| {
            let world = direct();
            world.browser.emit_last(SourceEvent::Open);
            world.advance(80);
            world.browser.fire(PageNotice::Visibility { hidden: true });
            let before = world.http().count(TASKS_URL);
            world.browser.message_last("task_changed", "{}", "3");
            world.settle();
            assert_eq!(world.http().count(TASKS_URL), before + 1);
        });
    }

    #[test]
    fn a_tab_that_starts_hidden_reads_nothing_until_it_is_shown() {
        in_page(|| {
            let world = World::with(|setup| {
                setup.browser.set_hidden(true);
                setup.browser.set_channel(ChannelSupport::None);
            });
            world.settle();
            world.advance(10_000);
            assert_eq!(world.http().count(TASKS_URL), 0);
            assert_eq!(world.browser.opened(), ["/api/events"]);
        });
    }

    #[test]
    fn coming_back_online_restarts_the_poll() {
        in_page(|| {
            let world = direct();
            let before = world.http().count(TASKS_URL);
            world.browser.fire(PageNotice::Online);
            world.advance(1);
            assert_eq!(world.http().count(TASKS_URL), before + 1);
        });
    }

    #[test]
    fn the_health_check_opens_the_stream_again_when_the_page_has_none() {
        in_page(|| {
            let world = direct();
            // The stream fails and the reconnect timer is cleared by hiding and showing.
            world.browser.fire(PageNotice::Visibility { hidden: true });
            world.browser.fire(PageNotice::Visibility { hidden: false });
            world.settle();
            let streams = world.browser.opened().len();
            world.browser.emit_last(SourceEvent::Open);
            world.advance(30_000);
            assert_eq!(world.browser.opened().len(), streams);
        });
    }

    #[test]
    fn leaving_the_page_stops_the_poll_and_closes_the_stream() {
        in_page(|| {
            let world = direct();
            assert_eq!(world.browser.open_count(), 1);
            world.browser.fire(PageNotice::BeforeUnload);
            world.settle();
            assert_eq!(world.browser.open_count(), 0);
            assert!(!world.driver.live_state().timers.poll);
        });
    }

    #[test]
    fn a_page_restored_from_the_cache_starts_again() {
        in_page(|| {
            let world = direct();
            world.browser.fire(PageNotice::BeforeUnload);
            world.settle();
            let streams = world.browser.opened().len();
            world
                .browser
                .fire(PageNotice::PageShow { persisted: false });
            world.settle();
            assert!(!world.driver.live_state().timers.poll);
            world.browser.fire(PageNotice::PageShow { persisted: true });
            world.advance(1);
            assert!(world.driver.live_state().timers.poll);
            assert_eq!(world.browser.opened().len(), streams + 1);
        });
    }
}

mod tabs {
    use super::*;

    fn pair(bus: &Rc<Bus>) -> (World, World) {
        let first = World::build(bus, 0, |setup| setup.browser.script_random(&[0.1]));
        first.settle();
        advance_all(bus, &[&first], 50);
        let second = World::build(bus, 1, |setup| setup.browser.script_random(&[0.2]));
        second.settle();
        advance_all(bus, &[&first, &second], 400);
        (first, second)
    }

    #[test]
    fn two_tabs_share_one_stream() {
        in_page(|| {
            let bus = Bus::new();
            let (first, second) = pair(&bus);
            assert_eq!(first.browser.opened(), ["/api/events"]);
            assert!(second.browser.opened().is_empty());
            assert!(first.driver.live_state().is_leader);
            assert!(!second.driver.live_state().is_leader);
            assert!(second.driver.live_state().sse_connected);
        });
    }

    #[test]
    fn two_tabs_that_start_together_end_with_one_stream() {
        in_page(|| {
            let bus = Bus::new();
            let first = World::build(&bus, 0, |setup| setup.browser.script_random(&[0.1]));
            let second = World::build(&bus, 1, |setup| setup.browser.script_random(&[0.2]));
            first.settle();
            second.settle();
            advance_all(&bus, &[&first, &second], 1000);
            let open = first.browser.open_count() + second.browser.open_count();
            assert_eq!(open, 1, "one stream for the group");
            let leaders = [&first, &second]
                .iter()
                .filter(|world| world.driver.live_state().is_leader)
                .count();
            assert_eq!(leaders, 1);
        });
    }

    #[test]
    fn an_event_of_the_leader_reaches_the_other_tab() {
        in_page(|| {
            let bus = Bus::new();
            let (first, second) = pair(&bus);
            first.browser.emit_last(SourceEvent::Open);
            advance_all(&bus, &[&first, &second], 100);
            let before = second.http().count(TASKS_URL);
            first.browser.message_last("task_changed", "{}", "9");
            advance_all(&bus, &[&first, &second], 100);
            assert_eq!(second.http().count(TASKS_URL), before + 1);
            assert_eq!(
                second.driver.live_state().last_event_id.as_deref(),
                Some("9")
            );
        });
    }

    #[test]
    fn a_config_change_shows_a_toast_in_every_tab() {
        in_page(|| {
            let bus = Bus::new();
            let (first, second) = pair(&bus);
            first.browser.emit_last(SourceEvent::Open);
            first
                .browser
                .message_last("config_changed", r#"{"hint": "changed"}"#, "");
            advance_all(&bus, &[&first, &second], 10);
            assert_eq!(first.status.toasts.borrow().len(), 1);
            assert_eq!(second.status.toasts.borrow().len(), 1);
        });
    }

    #[test]
    fn the_tab_that_saved_the_config_hears_no_toast_but_the_other_tab_does() {
        in_page(|| {
            let bus = Bus::new();
            let (first, second) = pair(&bus);
            first.browser.emit_last(SourceEvent::Open);
            second.ctx.seams().live.suppress_config_echo(None);
            first.browser.message_last("config_changed", "{}", "");
            advance_all(&bus, &[&first, &second], 10);
            assert_eq!(first.status.toasts.borrow().len(), 1);
            assert!(second.status.toasts.borrow().is_empty());
        });
    }

    #[test]
    fn a_leader_that_saved_the_config_keeps_the_event_from_the_other_tabs_as_the_old_page_does() {
        in_page(|| {
            let bus = Bus::new();
            let (first, second) = pair(&bus);
            first.browser.emit_last(SourceEvent::Open);
            first.ctx.seams().live.suppress_config_echo(None);
            first.browser.message_last("config_changed", "{}", "");
            advance_all(&bus, &[&first, &second], 10);
            assert!(first.status.toasts.borrow().is_empty());
            assert!(second.status.toasts.borrow().is_empty());
        });
    }

    #[test]
    fn the_seam_tells_the_mode_of_each_tab() {
        in_page(|| {
            let bus = Bus::new();
            let (first, second) = pair(&bus);
            assert_eq!(first.ctx.seams().live.shared_mode().as_str(), "leader");
            assert_eq!(second.ctx.seams().live.shared_mode().as_str(), "follower");
            let alone = direct();
            assert_eq!(alone.ctx.seams().live.shared_mode().as_str(), "direct");
        });
    }

    #[test]
    fn when_the_leader_goes_the_other_tab_opens_the_stream() {
        in_page(|| {
            let bus = Bus::new();
            let (first, second) = pair(&bus);
            first.browser.fire(PageNotice::BeforeUnload);
            advance_all(&bus, &[&first, &second], 300);
            assert_eq!(second.browser.opened(), ["/api/events"]);
            assert!(second.driver.live_state().is_leader);
        });
    }

    #[test]
    fn a_leader_that_goes_silent_is_replaced_after_five_seconds() {
        in_page(|| {
            let bus = Bus::new();
            let (first, second) = pair(&bus);
            // The first tab dies without a word: its channel closes and nothing is posted.
            first.ctx.dispose();
            advance_all(&bus, &[&second], 4000);
            assert!(second.browser.opened().is_empty(), "not yet stale");
            advance_all(&bus, &[&second], 6000);
            assert_eq!(second.browser.opened(), ["/api/events"]);
            assert!(second.driver.live_state().is_leader);
        });
    }

    #[test]
    fn a_tab_that_leaves_closes_its_channel() {
        in_page(|| {
            let bus = Bus::new();
            let (first, second) = pair(&bus);
            first.browser.fire(PageNotice::BeforeUnload);
            first.settle();
            assert!(!first.driver.live_state().channel);
            drop(second);
        });
    }
}

mod sign_in {
    use super::*;

    fn signed_out(world: &World) {
        world
            .http()
            .answer(TASKS_URL, 401, r#"{"error": "sign in"}"#);
    }

    #[test]
    fn a_signed_out_answer_reloads_the_page_and_writes_the_mark() {
        in_page(|| {
            let world = polling_only();
            signed_out(&world);
            world.advance(2000);
            assert_eq!(world.browser.reloads(), 1);
            let mark = world
                .ctx
                .session()
                .get("aiia.signInReloadAt")
                .expect("the mark was written");
            assert!(mark.parse::<f64>().is_ok());
        });
    }

    #[test]
    fn a_second_signed_out_answer_inside_thirty_seconds_does_not_reload() {
        in_page(|| {
            let world = polling_only();
            signed_out(&world);
            world.advance(2000);
            assert_eq!(world.browser.reloads(), 1);
            world.advance(20_000);
            assert_eq!(world.browser.reloads(), 1);
        });
    }

    #[test]
    fn after_thirty_seconds_the_page_reloads_again() {
        in_page(|| {
            let world = polling_only();
            signed_out(&world);
            world.advance(2000);
            world.advance(60_000);
            assert!(world.browser.reloads() >= 2);
        });
    }

    #[test]
    fn a_mark_that_another_tab_wrote_holds_the_reload_back() {
        in_page(|| {
            let world = polling_only();
            world
                .ctx
                .session()
                .set("aiia.signInReloadAt", &format!("{}", START_MS + 1500.0));
            signed_out(&world);
            world.advance(2000);
            assert_eq!(world.browser.reloads(), 0);
        });
    }

    #[test]
    fn a_page_with_typed_text_is_told_and_not_reloaded() {
        in_page(|| {
            let world = polling_only();
            world.page.set_answer("an unsent answer");
            signed_out(&world);
            world.advance(2000);
            assert_eq!(world.browser.reloads(), 0);
            assert_eq!(
                world.status.messages.borrow().as_slice(),
                [("status.signInEnded".to_owned(), StatusKind::Error)]
            );
        });
    }

    #[test]
    fn the_notice_comes_once_a_minute() {
        in_page(|| {
            let world = polling_only();
            world.page.set_answer("an unsent answer");
            signed_out(&world);
            world.advance(50_000);
            assert_eq!(world.status.messages.borrow().len(), 1);
            world.advance(30_000);
            assert_eq!(world.status.messages.borrow().len(), 2);
        });
    }

    #[test]
    fn a_picture_in_the_composer_counts_as_typed() {
        in_page(|| {
            let world = polling_only();
            world
                .images
                .by_task
                .borrow_mut()
                .insert(TaskId::from("t1"), vec![crate::state::ImageItem::default()]);
            signed_out(&world);
            world.advance(2000);
            assert_eq!(world.browser.reloads(), 0);
        });
    }
}

mod offline_recovery {
    use super::*;

    fn mark(world: &World, at_ms: f64) {
        world
            .ctx
            .session()
            .set("aiia:offline-recovered-at", &format!("{at_ms}"));
    }

    fn marked_world(tasks: &[serde_json::Value], seen: &str) -> World {
        let list = list_body(tasks);
        World::with(|setup| {
            setup.browser.set_channel(ChannelSupport::None);
            setup.http.answer(TASKS_URL, 200, &list);
            setup.handles.session.set("aiia:seen-task-ids", seen);
            setup.handles.session.set(
                "aiia:offline-recovered-at",
                &format!("{}", START_MS - 1000.0),
            );
        })
    }

    #[test]
    fn a_reload_with_tasks_present_announces_nothing() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            world.advance(500);
            assert!(world.hint.shown.borrow().is_empty());
            assert!(world.status.toasts.borrow().is_empty());
        });
    }

    #[test]
    fn after_an_offline_recovery_only_the_unseen_tasks_are_announced() {
        in_page(|| {
            let world = marked_world(
                &[
                    task_json("old", "active", 100),
                    task_json("new", "pending", 100),
                ],
                r#"["old"]"#,
            );
            world.settle();
            world.advance(3000);
            let shown = world.hint.shown.borrow().clone();
            assert_eq!(shown.len(), 1);
            assert_eq!(shown[0].0, 1);
            assert_eq!(shown[0].2, "prompt of new");
        });
    }

    #[test]
    fn a_stale_mark_announces_nothing() {
        in_page(|| {
            let world = marked_world(&[task_json("new", "pending", 100)], "[]");
            mark(&world, START_MS - 120_000.0);
            world.settle();
            world.advance(3000);
            assert!(world.hint.shown.borrow().is_empty());
        });
    }

    #[test]
    fn the_announcement_waits_for_the_notification_settings_for_three_seconds_at_most() {
        in_page(|| {
            let world = marked_world(&[task_json("new", "pending", 100)], "[]");
            *world.hooks.settings_gate.borrow_mut() = Some(Rc::new(Cell::new(false)));
            world.settle();
            assert!(world.hint.shown.borrow().is_empty());
            world.advance(2999);
            assert!(world.hint.shown.borrow().is_empty());
            world.advance(1);
            assert_eq!(world.hint.shown.borrow().len(), 1);
        });
    }

    #[test]
    fn the_announcement_comes_when_the_settings_are_applied_and_only_once() {
        in_page(|| {
            let world = marked_world(&[task_json("new", "pending", 100)], "[]");
            let gate = Rc::new(Cell::new(false));
            *world.hooks.settings_gate.borrow_mut() = Some(Rc::clone(&gate));
            world.settle();
            world.advance(100);
            assert!(world.hint.shown.borrow().is_empty());
            gate.set(true);
            world.settle();
            assert_eq!(world.hint.shown.borrow().len(), 1);
            world.advance(5000);
            assert_eq!(world.hint.shown.borrow().len(), 1);
        });
    }

    #[test]
    fn the_mark_is_used_up_by_the_first_list() {
        in_page(|| {
            let world = marked_world(&[], "[]");
            world.settle();
            assert_eq!(world.ctx.session().get("aiia:offline-recovered-at"), None);
        });
    }

    #[test]
    fn the_ids_of_the_list_are_remembered_for_the_next_recovery() {
        in_page(|| {
            let world = with_tasks(&[
                task_json("a", "active", 100),
                task_json("b", "pending", 100),
            ]);
            assert_eq!(
                world.ctx.session().get("aiia:seen-task-ids").as_deref(),
                Some(r#"["a","b"]"#)
            );
        });
    }
}

mod new_tasks {
    use super::*;

    #[test]
    fn one_new_task_shows_one_hint_with_its_words_after_150_milliseconds() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            answer_list(
                &world,
                &[
                    task_json("t1", "active", 100),
                    task_json("t2", "pending", 100),
                ],
            );
            read_now(&world);
            assert!(world.hint.shown.borrow().is_empty());
            world.advance(149);
            assert!(world.hint.shown.borrow().is_empty());
            world.advance(1);
            assert_eq!(
                world.hint.shown.borrow().as_slice(),
                [(1, Vec::new(), "prompt of t2".to_owned())]
            );
        });
    }

    #[test]
    fn two_new_tasks_inside_150_milliseconds_show_one_hint_with_two() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            answer_list(
                &world,
                &[
                    task_json("t1", "active", 100),
                    task_json("t2", "pending", 100),
                ],
            );
            read_now(&world);
            world.advance(100);
            answer_list(
                &world,
                &[
                    task_json("t1", "active", 100),
                    task_json("t2", "pending", 100),
                    task_json("t3", "pending", 100),
                ],
            );
            read_now(&world);
            world.advance(149);
            assert!(world.hint.shown.borrow().is_empty());
            world.advance(1);
            assert_eq!(
                world.hint.shown.borrow().as_slice(),
                [(2, Vec::new(), String::new())]
            );
        });
    }

    #[test]
    fn a_hidden_tab_announces_at_once() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            world.browser.fire(PageNotice::Visibility { hidden: true });
            answer_list(
                &world,
                &[
                    task_json("t1", "active", 100),
                    task_json("t2", "pending", 100),
                ],
            );
            world.browser.fire(PageNotice::Visibility { hidden: false });
            world.advance(1);
            assert!(world.http().count(TASKS_URL) >= 2);
        });
    }
}

/// A hook that writes down what `AppCtx` held when each call came.
struct OrderProbe {
    ctx: AppCtx,
    seen: RefCell<Vec<String>>,
}

impl BoardHooks for OrderProbe {
    fn remember_unsent(&self, _removed: &[TaskId], _completed: &[TaskId]) {
        self.seen.borrow_mut().push(format!(
            "remember_unsent with {} tasks",
            self.ctx.tasks.get_untracked().len()
        ));
    }

    fn show_remembered_options(&self) {
        self.seen.borrow_mut().push(format!(
            "show_remembered_options with {} tasks",
            self.ctx.tasks.get_untracked().len()
        ));
    }

    fn apply_pending_focus(&self) {
        self.seen
            .borrow_mut()
            .push("apply_pending_focus".to_owned());
    }
}

/// A tab bar that writes down what `AppCtx` held when each call came.
struct TabsProbe {
    ctx: AppCtx,
    seen: RefCell<Vec<String>>,
}

impl Tabs for TabsProbe {
    fn render(&self) {
        self.seen.borrow_mut().push(format!(
            "render with {} tasks and active {:?}",
            self.ctx.tasks.get_untracked().len(),
            self.ctx.active.get_untracked().map(|id| id.to_string())
        ));
    }

    fn ring_colors(&self, _old: Option<&TaskId>, _new: Option<&TaskId>) {
        self.seen.borrow_mut().push(format!(
            "ring_colors with active {:?}",
            self.ctx.active.get_untracked().map(|id| id.to_string())
        ));
    }

    fn clear_local(&self, id: &TaskId) {
        self.seen.borrow_mut().push(format!(
            "clear_local {id} with {} tasks",
            self.ctx.tasks.get_untracked().len()
        ));
    }

    fn set_active(&self, next: Option<TaskId>) {
        self.seen.borrow_mut().push(format!(
            "set_active {:?} while active is {:?}",
            next.map(|id| id.to_string()),
            self.ctx.active.get_untracked().map(|id| id.to_string())
        ));
    }

    fn apply_deep_link(&self) {}

    fn switch(&self, _id: &TaskId) {}
}

mod reads {
    use super::*;

    #[test]
    fn a_new_read_aborts_the_one_in_flight() {
        in_page(|| {
            let world = direct();
            world.http().hold(TASKS_URL);
            read_now(&world);
            let first = world.http().requests().last().cloned().expect("a request");
            read_now(&world);
            assert!(first.abort.expect("an abort handle").is_aborted());
            let second = world.http().requests().last().cloned().expect("a request");
            assert!(!second.abort.expect("an abort handle").is_aborted());
        });
    }

    #[test]
    fn a_read_asks_without_a_cache_and_gives_up_after_six_seconds() {
        in_page(|| {
            let world = direct();
            read_now(&world);
            let request = world.http().requests().last().cloned().expect("a request");
            assert_eq!(request.url, TASKS_URL);
            assert!(request.no_store);
            assert_eq!(request.timeout_ms, Some(6000));
        });
    }

    #[test]
    fn stopping_the_poll_aborts_the_read_in_flight() {
        in_page(|| {
            let world = direct();
            world.http().hold(TASKS_URL);
            read_now(&world);
            let request = world.http().requests().last().cloned().expect("a request");
            world.browser.fire(PageNotice::BeforeUnload);
            world.settle();
            assert!(request.abort.expect("an abort handle").is_aborted());
        });
    }

    #[test]
    fn an_answer_that_comes_after_the_abort_changes_nothing() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            world.http().hold(TASKS_URL);
            answer_list(&world, &[]);
            read_now(&world);
            world.browser.fire(PageNotice::BeforeUnload);
            world.http().release(TASKS_URL);
            world.settle();
            assert_eq!(world.task_ids(), ["t1"]);
        });
    }

    #[test]
    fn refresh_ends_when_the_read_has_ended() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            world.http().hold(TASKS_URL);
            let mut refresh = world.ctx.seams().live.refresh();
            world.settle();
            assert!(is_pending(&mut refresh));
            world.http().release(TASKS_URL);
            world.settle();
            assert!(!is_pending(&mut refresh));
        });
    }

    #[test]
    fn refresh_ends_at_once_when_a_newer_read_aborts_it() {
        in_page(|| {
            let world = direct();
            world.http().hold(TASKS_URL);
            let mut first = world.ctx.seams().live.refresh();
            world.settle();
            assert!(is_pending(&mut first));
            let _second = world.ctx.seams().live.refresh();
            assert!(!is_pending(&mut first));
        });
    }

    #[test]
    fn refresh_of_a_hidden_page_ends_at_once() {
        in_page(|| {
            let world = World::with(|setup| {
                setup.browser.set_hidden(true);
                setup.browser.set_channel(ChannelSupport::None);
            });
            world.settle();
            let mut refresh = world.ctx.seams().live.refresh();
            assert!(!is_pending(&mut refresh));
        });
    }

    #[test]
    fn the_details_of_the_active_task_are_asked_for_and_shown() {
        in_page(|| {
            let world = World::with(|setup| {
                setup.browser.set_channel(ChannelSupport::None);
                setup.http.answer(
                    TASKS_URL,
                    200,
                    &list_body(&[task_json("t1", "active", 100)]),
                );
                setup.http.answer(
                    "/api/tasks/t1",
                    200,
                    &json!({
                        "success": true,
                        "task": {
                            "task_id": "t1",
                            "status": "active",
                            "prompt": "the whole prompt",
                            "predefined_options": ["x", "y"],
                            "predefined_options_defaults": [false, true],
                            "remaining_time": 90,
                            "auto_resubmit_timeout": 240
                        }
                    })
                    .to_string(),
                );
            });
            world.settle();
            assert_eq!(world.http().count("/api/tasks/t1"), 1);
            assert!(
                world
                    .hook_calls()
                    .contains(&"show_details t1 the whole prompt".to_owned())
            );
            assert!(
                world
                    .options
                    .calls
                    .all()
                    .contains(&"remember t1 [\"x\", \"y\"] [false, true]".to_owned()),
                "the option boxes keep the set: {:?}",
                world.options.calls.all()
            );
        });
    }

    #[test]
    fn load_details_through_the_seam_ends_when_the_request_has_ended() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            world.http().answer(
                "/api/tasks/t1",
                200,
                r#"{"success": true, "task": {"task_id": "t1", "status": "active", "prompt": "p"}}"#,
            );
            world.http().hold("/api/tasks/t1");
            let mut load = world.ctx.seams().live.load_details(&"t1".into());
            world.settle();
            assert!(is_pending(&mut load));
            world.http().release("/api/tasks/t1");
            world.settle();
            assert!(!is_pending(&mut load));
        });
    }

    #[test]
    fn details_of_a_task_that_is_not_active_are_remembered_and_not_shown() {
        in_page(|| {
            let world = with_tasks(&[
                task_json("t1", "active", 100),
                task_json("t2", "pending", 100),
            ]);
            world.http().answer(
                "/api/tasks/t2",
                200,
                r#"{"success": true, "task": {"task_id": "t2", "status": "pending", "prompt": "p2", "predefined_options": ["z"], "predefined_options_defaults": [true]}}"#,
            );
            let calls_before = world.hook_calls().len();
            let load = world.ctx.seams().live.load_details(&"t2".into());
            drop(load);
            world.settle();
            let calls = world.hook_calls();
            assert!(
                !calls[calls_before..]
                    .iter()
                    .any(|call| call.starts_with("show_details t2"))
            );
            assert!(
                world
                    .options
                    .calls
                    .all()
                    .contains(&"remember t2 [\"z\"] [true]".to_owned()),
                "the option boxes keep the set: {:?}",
                world.options.calls.all()
            );
        });
    }

    #[test]
    fn a_details_load_that_failed_logs_the_error_line_of_the_old_page() {
        let failed = "Load task details failed:";
        let unreadable = format!("{failed} the request failed or its body was not JSON");
        // The old function returned for a task that is not the active one before it looked at
        // `success`, and logged a request or a body that failed whichever task it was.
        let cases: [(&str, &str, Option<&str>, Vec<String>); 8] = [
            (
                "the active task, no with a reason",
                "t1",
                Some(r#"{"success": false, "error": "Task not found"}"#),
                vec![format!("{failed} Task not found")],
            ),
            (
                "the active task, no without a reason",
                "t1",
                Some(r#"{"success": false}"#),
                vec![format!("{failed} undefined")],
            ),
            (
                "the active task, yes without a task",
                "t1",
                Some(r#"{"success": true}"#),
                vec![format!("{failed} the answer has no task")],
            ),
            (
                "the active task, a body that is not JSON",
                "t1",
                Some("<html>not json</html>"),
                vec![unreadable.clone()],
            ),
            (
                "the active task, the network failed",
                "t1",
                None,
                vec![unreadable.clone()],
            ),
            (
                "another task, no with a reason",
                "t2",
                Some(r#"{"success": false, "error": "gone"}"#),
                Vec::new(),
            ),
            (
                "another task, a body that is not JSON",
                "t2",
                Some("<html>not json</html>"),
                vec![unreadable],
            ),
            (
                "the active task, shown",
                "t1",
                Some(
                    r#"{"success": true, "task": {"task_id": "t1", "status": "active", "prompt": "p"}}"#,
                ),
                Vec::new(),
            ),
        ];
        for (name, asked, answer, expected) in cases {
            in_page(|| {
                let world = with_tasks(&[
                    task_json("t1", "active", 100),
                    task_json("t2", "pending", 100),
                ]);
                // The active task asked for its details at the start, and no route answered.
                let before = world.browser.errors().len();
                let url = format!("/api/tasks/{asked}");
                match answer {
                    Some(body) => {
                        world.http().answer(&url, 200, body);
                    }
                    None => world.go_offline(&url),
                }
                let load = world.ctx.seams().live.load_details(&asked.into());
                drop(load);
                world.settle();
                assert_eq!(world.browser.errors()[before..], expected[..], "{name}");
            });
        }
    }

    #[test]
    fn the_tab_bar_is_told_in_the_order_of_the_old_page() {
        in_page(|| {
            let world = World::with(|setup| setup.browser.set_channel(ChannelSupport::None));
            let probe = Rc::new(TabsProbe {
                ctx: world.ctx,
                seen: RefCell::default(),
            });
            world.ctx.update_seams(|seams| seams.tabs = probe.clone());
            answer_list(&world, &[task_json("t1", "active", 100)]);
            world.settle();
            assert_eq!(
                probe.seen.borrow().as_slice(),
                [
                    "set_active Some(\"t1\") while active is None",
                    "ring_colors with active Some(\"t1\")",
                    "render with 1 tasks and active Some(\"t1\")",
                ]
            );
        });
    }

    #[test]
    fn a_task_that_goes_is_forgotten_and_its_text_offered_back_while_the_old_list_is_still_there() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            let hooks = Rc::new(OrderProbe {
                ctx: world.ctx,
                seen: RefCell::default(),
            });
            world.ctx.seams().hooks.add(hooks.clone());
            let tabs = Rc::new(TabsProbe {
                ctx: world.ctx,
                seen: RefCell::default(),
            });
            world.ctx.update_seams(|seams| seams.tabs = tabs.clone());
            answer_list(&world, &[]);
            read_now(&world);
            assert_eq!(
                hooks.seen.borrow().first().map(String::as_str),
                Some("remember_unsent with 1 tasks")
            );
            let forget = tabs
                .seen
                .borrow()
                .iter()
                .find(|line| line.starts_with("clear_local"))
                .cloned();
            assert_eq!(forget.as_deref(), Some("clear_local t1 with 1 tasks"));
            assert_eq!(world.task_ids(), Vec::<String>::new());
            assert_eq!(world.page.display(Part::NoContent), "flex");
            assert_eq!(world.ctx.active.get_untracked(), None);
        });
    }

    #[test]
    fn the_record_of_a_task_that_goes_is_dropped_from_the_context() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            world.ctx.with_task_local(&"t1".into(), |local| {
                local.text = Some("draft".to_owned());
            });
            answer_list(&world, &[]);
            read_now(&world);
            let has = world
                .ctx
                .per_task
                .with_value(|records| records.contains_key(&TaskId::from("t1")));
            assert!(!has);
        });
    }

    #[test]
    fn the_session_keeps_the_ids_that_the_page_has_seen() {
        in_page(|| {
            let world = with_tasks(&[task_json("a", "active", 100)]);
            answer_list(
                &world,
                &[
                    task_json("a", "active", 100),
                    task_json("b", "pending", 100),
                ],
            );
            read_now(&world);
            assert_eq!(
                world.ctx.session().get("aiia:seen-task-ids").as_deref(),
                Some(r#"["a","b"]"#)
            );
        });
    }

    #[test]
    fn a_failed_read_changes_nothing() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            world.go_offline(TASKS_URL);
            read_now(&world);
            assert_eq!(world.task_ids(), ["t1"]);
        });
    }

    #[test]
    fn an_answer_that_says_failure_changes_nothing() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            world
                .http()
                .answer(TASKS_URL, 200, r#"{"success": false, "error": "boom"}"#);
            read_now(&world);
            assert_eq!(world.task_ids(), ["t1"]);
        });
    }

    #[test]
    fn the_hooks_hear_that_a_live_service_answered() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            assert!(world.hook_calls().contains(&"service_answered".to_owned()));
        });
    }

    #[test]
    fn the_hooks_run_in_the_order_they_were_added() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            let first = Rc::new(OrderProbe {
                ctx: world.ctx,
                seen: RefCell::default(),
            });
            let second = Rc::new(OrderProbe {
                ctx: world.ctx,
                seen: RefCell::default(),
            });
            world.ctx.seams().hooks.add(first.clone());
            world.ctx.seams().hooks.add(second.clone());
            world.ctx.seams().live.switch_began(&"t1".into());
            world.settle();
            assert_eq!(first.seen.borrow().len(), second.seen.borrow().len());
        });
    }
}

mod seam {
    use super::*;

    #[test]
    fn the_seam_reads_with_the_reason_it_is_given() {
        in_page(|| {
            let world = direct();
            let before = world.http().count(TASKS_URL);
            world
                .ctx
                .seams()
                .live
                .read(aiia_ui_core::live::ReadReason::ActivateFailed);
            world.settle();
            assert_eq!(world.http().count(TASKS_URL), before + 1);
        });
    }

    #[test]
    fn refresh_page_reloads() {
        in_page(|| {
            let world = direct();
            world.ctx.seams().live.refresh_page();
            assert_eq!(world.browser.reloads(), 1);
        });
    }

    #[test]
    fn the_export_for_the_browser_test_is_refused_while_no_page_runs() {
        assert!(!crate::tasks_sync::suppress_config_echo(5000.0));
    }

    #[test]
    fn the_export_for_the_browser_test_arms_the_window_of_the_running_page() {
        in_page(|| {
            let world = direct();
            crate::tasks_sync::RUNNING
                .with(|running| *running.borrow_mut() = Rc::downgrade(&world.driver));
            world.browser.emit_last(SourceEvent::Open);
            assert!(crate::tasks_sync::suppress_config_echo(5000.0));
            world.browser.message_last("config_changed", "{}", "");
            world.advance(10);
            assert!(world.status.toasts.borrow().is_empty());
            crate::tasks_sync::RUNNING.with(|running| *running.borrow_mut() = std::rc::Weak::new());
        });
    }

    #[test]
    fn the_seam_knows_whether_the_stream_is_connected() {
        in_page(|| {
            let world = direct();
            assert!(!world.ctx.seams().live.sse_connected());
            world.browser.emit_last(SourceEvent::Open);
            assert!(world.ctx.seams().live.sse_connected());
        });
    }

    #[test]
    fn a_switch_holds_the_read_back_until_it_settles() {
        in_page(|| {
            let world = with_tasks(&[
                task_json("t1", "active", 100),
                task_json("t2", "pending", 100),
            ]);
            let live = world.ctx.seams().live;
            assert!(!live.is_switching());
            live.switch_began(&"t2".into());
            assert!(live.is_switching());
            let before = world.http().count(TASKS_URL);
            read_now(&world);
            assert_eq!(world.http().count(TASKS_URL), before, "held");
            live.switch_settled();
            world.settle();
            assert_eq!(
                world.http().count(TASKS_URL),
                before + 1,
                "made when it settles"
            );
            assert!(!live.is_switching());
        });
    }

    #[test]
    fn a_switch_makes_the_task_the_active_one_and_tells_the_tab_bar_once() {
        in_page(|| {
            let world = with_tasks(&[
                task_json("t1", "active", 100),
                task_json("t2", "pending", 100),
            ]);
            world.ctx.seams().live.switch_began(&"t2".into());
            assert_eq!(
                world.ctx.active.get_untracked().map(|id| id.to_string()),
                Some("t2".to_owned())
            );
            let calls = world.tabs.calls.all();
            assert_eq!(
                calls.iter().filter(|call| *call == "set_active t2").count(),
                1,
                "{calls:?}"
            );
        });
    }

    #[test]
    fn the_countdown_of_a_task_is_there_for_the_tab() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            assert!(world.ctx.seams().live.countdown(&"t1".into()).is_some());
            assert!(world.ctx.seams().live.countdown(&"nobody".into()).is_none());
        });
    }

    #[test]
    fn clearing_the_countdown_of_an_answered_task_stops_it() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            world.ctx.seams().live.clear_countdown(&"t1".into());
            assert!(world.ctx.seams().live.countdown(&"t1".into()).is_none());
        });
    }

    #[test]
    fn the_ticker_draws_the_countdown_every_second() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 100)]);
            let before = world
                .hook_calls()
                .iter()
                .filter(|call| call.starts_with("draw t1"))
                .count();
            world.advance(3000);
            let after = world
                .hook_calls()
                .iter()
                .filter(|call| call.starts_with("draw t1"))
                .count();
            assert!(after >= before + 3, "{before} then {after}");
        });
    }

    #[test]
    fn typing_near_the_end_asks_the_server_for_sixty_more_seconds() {
        in_page(|| {
            let world = with_tasks(&[task_json("t1", "active", 10)]);
            world.http().answer(
                "/api/tasks/t1/extend",
                200,
                r#"{"success": true, "remaining_time": 70, "extends_used": 0, "extends_max": 3}"#,
            );
            world.ctx.seams().live.typed();
            world.advance(1500);
            let requests: Vec<_> = world
                .http()
                .requests()
                .into_iter()
                .filter(|request| request.url == "/api/tasks/t1/extend")
                .collect();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].method, Method::Post);
            let Body::Json(text) = &requests[0].body else {
                panic!("the extension is sent as JSON");
            };
            assert_eq!(text, r#"{"seconds":60,"reason":"typing"}"#);
        });
    }
}

mod teardown {
    use super::*;

    #[test]
    fn dispose_closes_the_stream_and_stops_every_timer() {
        in_page(|| {
            let world = direct();
            world.browser.emit_last(SourceEvent::Open);
            assert_eq!(world.browser.open_count(), 1);
            world.ctx.dispose();
            assert_eq!(world.browser.open_count(), 0);
            assert!(world.browser.listening().is_empty());
            let before = world.http().requests().len();
            world.advance(60_000);
            assert_eq!(world.http().requests().len(), before);
            assert_eq!(world.handles.scheduler.pending(), 0);
        });
    }

    #[test]
    fn dispose_aborts_the_read_in_flight() {
        in_page(|| {
            let world = direct();
            world.http().hold(TASKS_URL);
            read_now(&world);
            let request = world.http().requests().last().cloned().expect("a request");
            world.ctx.dispose();
            assert!(request.abort.expect("an abort handle").is_aborted());
        });
    }

    #[test]
    fn an_election_in_progress_does_not_open_a_stream_after_dispose() {
        in_page(|| {
            let world = World::alone();
            world.settle();
            world.ctx.dispose();
            world.advance(1000);
            assert!(world.browser.opened().is_empty());
        });
    }
}

mod prompts {
    use aiia_contract::vectors::{Replay, load};
    use aiia_types::page::FeedbackPrompts;
    use leptos::prelude::Set;

    use super::*;

    #[test]
    fn the_answers_of_the_server_replace_the_prompts_as_in_the_old_script() {
        let vectors = load("ui_s2_live").unwrap();
        let cases = vectors["prompts"].as_array().unwrap();
        assert!(cases.len() >= 15, "the recording is not a stub");
        let mut replay = Replay::new();
        for case in cases {
            in_page(|| {
                let status = u16::try_from(case["http"]["status"].as_u64().unwrap()).unwrap();
                let body = match &case["body"] {
                    serde_json::Value::String(text) if text == "throw" => "{not json".to_owned(),
                    other => other.to_string(),
                };
                let world = World::with(|setup| {
                    setup.http.answer(PROMPTS_URL, status, &body);
                });
                let sentinel = FeedbackPrompts {
                    frontend_countdown: 7,
                    ..FeedbackPrompts::default()
                };
                world.ctx.prompts.set(sentinel.clone());
                world.settle();
                let got = json!({
                    "accepted": world.ctx.prompts.get_untracked() != sentinel,
                    "file": world.page.config_path(),
                });
                let want = json!({
                    "accepted": case["accepted"],
                    "file": case["file_key_removed"]
                        .as_bool()
                        .unwrap_or(false)
                        .then(|| case["file_value"].clone()),
                });
                replay.check("prompts", case, &got, &want);
            });
        }
        replay.finish("ui_s2_live prompts");
    }
}
