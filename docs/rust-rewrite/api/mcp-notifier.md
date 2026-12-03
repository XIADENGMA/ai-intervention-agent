# API map: mcp-notifier

Slice `mcp-notifier`, branch `rust-rewrite-mcp-notifier`. This slice sends the notification of a new task (desktop, sound and Bark) when the tool `interactive_feedback` creates the task. It takes the Bark push back when the task ends. The Rust code is in `crates/ai-intervention-agent/src/mcp/notifier.rs` (the hook and the notifier), `mcp/channels.rs` (when the desktop and sound channels exist) and `mcp/server.rs` (the wiring). Paths below start at `ai_intervention_agent::mcp` unless they say otherwise. The fake Bark server of the scenario driver is in `crates/aiia-contract/src/fake_bark.rs` and `crates/aiia-contract/src/mcp/`.

Each table lists a name of a Python file that this slice ports, with the Rust counterpart or "dropped" and the reason. A Python name that starts with an underscore is private. Its Rust counterpart is private too unless the table says otherwise.

`api/mcp.md` still names `NoNotifier` as the stand-in of the seam `NewTaskNotifier`, and it says that a later worker adds the stop of the manager to `cleanup_services`. This map replaces those rows. The binary uses `ManagerNotifier`, and `NoNotifier` stays for tests that need no channel. That file belongs to another slice and this slice did not edit it.

How to read the Rust side:

- There is no global. Python makes `notification_manager = NotificationManager()` when the module is imported. Rust makes one `NotificationManager` in `serve_stdio_in`, before the Web UI provider, and a `ManagerNotifier` owns it. Two notifiers in one process behave as two MCP processes, and the tests use that.
- `ManagerNotifier` implements `NewTaskNotifier`. Its methods block on the runtime of the process. The tool calls `new_task`, `retract` with a timeout and `wait_for_retractions` from `spawn_blocking`. It calls `retract` without a timeout from async code, where the method returns at once.
- The settings come from the live configuration. `ManagerNotifier::new_task` applies `ConfigHandle::snapshot().notification` to the manager before each send. Nothing in this slice reads the config file.
- `NotificationManager`, the providers and `bark_options` belong to the `notify` slice. This slice does not edit them.
- The notifier takes a `Clock` and gives it to the manager. It reads no time itself. The grace of the exit is the constant `EXIT_GRACE`.
- Log lines use the target `ai_intervention_agent.server_feedback`, which is the logger of the Python file that this code ports. The text of each line is the Python text.

## `server_feedback.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `_new_request_title` | `notifier::new_request_title`, `notifier::new_request_title_with` | The locale key `notify.newRequestTitle` in the language of `web_ui.language`. `auto` asks the system (`i18n::detect_system_lang`), and English stands in when it cannot say. `_with` takes the system language as a closure, so a test sets it. |
| `_dispatch_new_task_notification` | `NewTaskNotifier::new_task`, `ManagerNotifier::new_task` | Applies the settings, resolves the link, builds the request and sends it. An immediate send waits for the channels. The pure parts are `notifier::message_preview`, `task_metadata`, `external_base_url` and `new_task_request`. |
| `message[:100]` and `"..."` | `notifier::message_preview`, `notifier::PREVIEW_CHARS` | Counts characters, as Python slices a `str`. It never splits a character. It can split a base letter from the mark that follows. |
| `metadata` with `task_id`, `source`, `BARK_FULL_MESSAGE_KEY`, `base_url` | `notifier::task_metadata`, `notifier::TASK_SOURCE` | Keys in this order. The full prompt is cut at `BARK_FULL_MESSAGE_MAX` characters and goes in only when `bark_markdown` is on. `base_url` goes in only when it is not empty. |
| `bark_options.as_flag(getattr(config, "bark_markdown", False))` | the field `bark_markdown` of the typed `NotificationConfig` | The typed config holds a `bool`. How a file value becomes one is up to the config slice. |
| `server_config.resolve_external_base_url(web_ui_config, for_external_use=True)` | `notifier::external_base_url`, which calls `web::system_host::base_url::resolve_external_base_url` | The `except Exception` around the call has no counterpart, because the Rust function returns a string. |
| `send_notification(title, message, trigger=IMMEDIATE, types=[SYSTEM, SOUND, BARK], metadata, skip_unavailable=True)` | `notifier::new_task_request` builds a `NotificationRequest`. `NotificationManager::send_notification` sends it. | Same trigger, same three channels in the same order, `skip_unavailable` on. |
| the two `logger.debug` lines after the send | the same two lines in `ManagerNotifier::new_task` | "已为任务 … 发送通知，事件 ID" and "任务 … 通知已跳过". |
| `asyncio.to_thread(_dispatch_new_task_notification, ...)` | `tokio::task::spawn_blocking` in `FeedbackService::post_task` | An immediate send waits for the channels, so it must not run on the event loop. |
| the `except Exception` of the dispatch, "发送任务通知失败" | the `JoinError` arm in `FeedbackService::post_task` | A provider that cannot send logs the reason inside the manager. Nothing in `new_task` can raise, so the arm only covers a panic of the thread. The text is the Python text. Rust adds no traceback. |
| `NOTIFICATION_AVAILABLE` and the guards around it | dropped | Python imports the notification module in a `try`. Rust always has a notifier. `NoNotifier` is the case "not available": it sends nothing and `wait_for_retractions` is true. |
| `_retract_bark_push(task_id, timeout=None)` | `NewTaskNotifier::retract(task_id, Option<Duration>)`, `ManagerNotifier::retract_in_background` | `None` gives the work to the Bark channel and returns at once. `Some(t)` waits up to `t` on the calling thread. Neither fails the call. |
| `_wait_for_bark_retractions(timeout)` | `NewTaskNotifier::wait_for_retractions(Duration) -> bool` | True when every withdrawal in the background ended. |
| the calls of `_retract_bark_push` before the wait (cancel window) | `FeedbackService::cancel_cleanup`, called twice by `post_task` | The first statement of the clean-up, before the close of the task. One call is for a cancel during the post of the task and the other for a cancel during the dispatch. |
| the call in the `finally` of `wait_for_task_completion` | the end of the loop in `FeedbackService::wait_for_task_completion` | Runs for an answer, a timeout, a task that the Web UI lost and a cancel, before the task is settled. |
| `_retract_pushes_at_exit` | `FeedbackService::retract_pushes_at_exit` (private, async, `feedback.rs`) | One withdrawal for each task that was listed when the exit path began, in list order, each limited to 1.0 s, on one blocking thread and inside a budget of 1.5 s. Then `wait_for_retractions` with what is left. It runs for a task whose close failed too, and with no task it only waits. |
| `_close_tasks_then_die` | the stop branch of `serve_stdio_in` | SIGTERM runs the exit path of the server and ends with 143. The manager is not stopped, as in Python. |
| the notification block of `launch_feedback_ui` with `source="launch_feedback_ui"` | dropped | `launch_feedback_ui` is a deprecated Python API, as its docstring says. Tests, `scripts/manual_test.py` and `FeedbackServiceContext` call it, and the MCP tool does not. `api/mcp.md` maps it to `FeedbackService::run` and has no function of its own for it. Every push of Rust has the source `interactive_feedback`. |

## `notification_manager.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `notification_manager`, the object of the module | `ManagerNotifier::for_process`, built in `serve_stdio_in` | One manager for each MCP process, as in Python. It holds the Bark channel only until `register_channels` runs. The in-flight file is beside the config file. |
| `NotificationManager.refresh_config_from_file` | `NotificationManager::apply_config(config.snapshot().notification.clone())`, called by `ManagerNotifier::new_task` | The snapshot is the live configuration, so the check of the file mtime and of `cache_epoch` has no counterpart. `apply_config` adds or removes the Bark channel when `bark_enabled` changes, as `_update_bark_provider` does. |
| `NotificationManager.send_notification` | `NotificationManager::send_notification` | The `notify` slice. |
| `NotificationManager.retract_task`, `wait_for_retractions` | `NotificationManager::retract_task`, `NotificationManager::wait_for_retractions` | The `notify` slice. `ManagerNotifier` reaches them through the trait. |
| `NotificationManager.shutdown(wait=False, grace_period=1.5)` and the `atexit` hook | `ManagerNotifier::shutdown`, `notifier::EXIT_GRACE` | Called from `serve_stdio_in` when the input ends and on a stop that is not SIGTERM, after the exit path took the pushes back. The manager closes the channels. |
| `initialize_notification_system(config)` | `ManagerNotifier::register_channels`, which calls `NotificationManager::initialize_notification_system` | Makes the channels that the settings turn on, and the desktop channel where the system has one. A channel that was there is closed and replaced, the Bark channel included, so its ledger starts empty. |

## `service_manager.py`, `server_config.py`, `server.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `resolve_external_base_url` | `web::system_host::base_url::resolve_external_base_url` | Ported by the web slice. `mcp/notifier.rs` imports it. The crate is one compilation unit and `mcp/web_client.rs` already imports from `web/`, so there is no cycle and no reason to move it. No second copy exists. |
| `service_manager.NOTIFICATION_AVAILABLE`, `_ensure_notification_system_loaded`, `_notification_initialized`, `_notification_manager_singleton`, `_initialize_notification_system_fn` | dropped | There is no lazy import. The notifier exists before the first request. |
| `init_notification_fn(nm_singleton.get_config())` at the entry of `_start_web_service_locked` | `channels::RegistersChannels`, `channels::StartsWebUi` | Python registers the desktop and sound channels only in a process that starts a Web UI. A process that attaches to a Web UI has the Bark channel only, and `skip_unavailable` drops the other two. `RegistersChannels` wraps `ManagedWebUi` and registers after `ensure_running`, when the processes that the provider keeps are not the set that it registered for. A second start registers again, as Python does. A start that failed after it spawned a process registers too. |
| `ServiceManager.cleanup_all(shutdown_notification_manager=True)`, the notification part | `ManagerNotifier::shutdown` in `serve_stdio_in` | `ManagedWebUi::cleanup` has the process part. Python stops the manager here only when the system was loaded, and again in `atexit`. Rust stops it once, at the end. |
| `cleanup_services()` after a `KeyboardInterrupt` in `main`, and the `atexit` hook after a normal end | the stop branch and the input end branch of `serve_stdio_in`: `provider.cleanup()`, then `ManagerNotifier::shutdown` | The manager is stopped last, so the exit path has taken the pushes back before the channels close. |
| `cleanup_services(shutdown_notification_manager=False)` in the retry loop of `main` | dropped | The retry loop is not ported (`api/mcp.md`). |

## The MCP process

| Rust | What it does |
| --- | --- |
| `notifier::NewTaskNotifier`, `NewTask`, `NoNotifier` | The seam that `FeedbackService` calls, the data of one new task, and the notifier that sends nothing. |
| `notifier::ManagerNotifier::{new, for_process, manager, register_channels, shutdown}` | The notifier on a manager. `for_process` builds the manager from the notification settings, with the in-flight file beside the config file and the Bark channel only. |
| `channels::RegistersChannels::new(provider, notifier)` | The Web UI provider that registers the channels after a start. `provider_for` wraps `ManagedWebUi` with it. The attach-only provider is not wrapped. |
| `server::serve_stdio_in` | Builds the notifier first, gives it to `provider_for` and to `assemble`, and stops it after `provider.cleanup()`. |
| `aiia_contract::fake_bark::FakeBark` and the `bark` key of an MCP scenario | A fake Bark server that a scenario starts before the Web UI and the MCP server. `{{bark_url}}` and its siblings stand in for its address. The step `bark_log` waits for a number of requests and records them. The normalizer turns the push id of a task into `<push_id:task_id>`. |

## What the tests hold

| File | What it proves |
| --- | --- |
| `contract/vectors/mcp_notifier.json.gz` (from `tools/golden/vectors/mcp_notifier.py`), replayed by `tests/vectors_mcp_notifier.rs` (3 tests) | The real `_dispatch_new_task_notification` against a manager that writes down its calls, in 856 cases: the title for 25 language settings against 4 system languages (100), the cut of the message at 100 characters and of the full prompt at 4000 in alphabets of one to four bytes (156), and random tasks, addresses and config sections (600). |
| `src/mcp/notifier.rs`, module `tests` (23 tests) | The pure parts, and the notifier on a manager with a channel that writes down its calls: the request of a task, the desktop channel only when the settings say so, the settings read again for each task, a withdrawal with and without a timeout from async code and from a thread with no runtime, the wait, and the state after the shutdown. |
| `src/mcp/channels.rs`, module `tests` (6 tests) | An attach-only process keeps the Bark channel only. A start registers the channels. The same Web UI does not register twice. A second start does. A start that failed still registers. The rest of the provider passes through. |
| `tests/mcp_notifier.rs` (21 tests) | The real manager and the real Bark channel against the fake server, partly through `FeedbackService`: the fields of the push, markdown, retraction on and off, Bark off, a stuck server, an unreachable server, the exit path, a whole call, a cancelled call and a task that the Web UI lost. |
| `tests/mcp_exit_path.rs` (6 tests, unchanged) | The order and the budgets of the exit path with a notifier that writes down its calls. |
| contract scenarios `mcp_notify_*` (17) | The same rules on the Python server and the Rust server, compared by what the fake Bark server saw. |

The 17 scenarios. Each golden was recorded twice from the Python server, and `cargo xtask contract mcp-verify mcp_notify` replays it on the Rust binary.

| Scenario | What it pins |
| --- | --- |
| `mcp_notify_push_and_retract` | One push for the task. The answer sends one delete with the same id. |
| `mcp_notify_cancel_retracts` | A cancel during the wait sends the delete. The call is not answered. |
| `mcp_notify_cancel_while_pushing` | A cancel while the Bark server still holds the answer to the push. The delete comes after the push. |
| `mcp_notify_exit_input_closed` | The end of the input takes the push back before the server ends. |
| `mcp_notify_exit_signal_term` | SIGTERM takes the push back and the server ends with 143. |
| `mcp_notify_exit_bark_stuck` | A Bark server that holds the delete for 30 s does not keep the server from ending with 0. |
| `mcp_notify_answer_not_held_by_bark` | A delete that the Bark server holds for 4 s does not hold the answer of the call. |
| `mcp_notify_multibyte_cut` | 101 characters, the last five of them emoji. The push keeps 100 characters and adds three dots. |
| `mcp_notify_markdown_long_prompt` | `bark_markdown` on and a prompt of 6000 characters. The body keeps 100 characters. The markdown field holds the prompt up to the byte budget of the push. |
| `mcp_notify_bark_server_error` | The push gets a 500. The call is not affected. The delete is sent when the task ends. |
| `mcp_notify_bark_error_retried` | The first push gets a 500 and one retry with no delay is allowed. The server sees the push twice and then the delete. |
| `mcp_notify_bark_off` | Bark off. The fake server sees no request. |
| `mcp_notify_retract_off` | `bark_retract` off. The push has no id and the end of the task sends no delete. |
| `mcp_notify_click_link` | `bark_action` is `url` and `web_ui.external_base_url` is set. The push carries `url`. |
| `mcp_notify_click_link_loopback` | `bark_action` is `url` and the address is a loopback one. The push has no `url`. |
| `mcp_notify_title_env_language` | `web_ui.language` is `en` and the environment says `zh-TW`. The title is in traditional Chinese. |
| `mcp_notify_title_auto_language` | `auto` and `LANG=zh_CN.UTF-8`. The title is in simplified Chinese. |

The cut of the full prompt at 4000 characters cannot show on the wire. The Bark channel then cuts the markdown to the byte budget of the push, 3500 bytes, which is below 4000 characters. A scenario for that cut was tried and removed. The vectors and two unit tests pin the 4000.

Mutation checks. Each change was made in the Rust code, the tests and scenarios ran, and the code was restored. `git status` was clean after each one.

| Change | What failed |
| --- | --- |
| The title ignores the language, the metadata has no full prompt and no base URL | 4 scenarios (`mcp_notify_title_env_language`, `mcp_notify_title_auto_language`, `mcp_notify_markdown_long_prompt`, `mcp_notify_click_link`), the 3 vector tests, 4 unit tests, and `the_push_shows_the_start_of_a_long_prompt_and_markdown_holds_all_of_it` |
| Every call of `retract` in `feedback.rs` is removed | 14 of 16 scenarios (not `mcp_notify_bark_off` and `mcp_notify_retract_off`), 4 flow tests, 5 of 6 tests of `tests/mcp_exit_path.rs`, 4 tests of `tests/mcp_notifier.rs` |
| Only the withdrawal of the exit path is removed | `mcp_notify_exit_signal_term` and no other scenario. The two scenarios that close stdin still pass, because the call that is cut off takes its own push back. |
| Only the withdrawal of `cancel_cleanup` is removed | `mcp_notify_cancel_while_pushing` and no other scenario |
| The cut of the message counts something other than characters | `mcp_notify_multibyte_cut` and no other scenario |
| Only the withdrawal at the end of the wait is removed | `a_task_the_web_ui_lost_still_takes_the_push_back`, `a_call_pushes_at_the_start_and_takes_the_push_back_when_it_is_answered` and `a_cancelled_call_takes_the_push_back` |
| The end of the wait also waits up to 10 s for the retraction | `mcp_notify_answer_not_held_by_bark`. The answer comes after the 4 s of the held delete and the receive step times out at 2.5 s. Only this scenario ran with this change. |

## Python tests found

Seventy-two Python tests reach the code of this slice. 24 of them name `_new_request_title`, `_dispatch_new_task_notification`, `_retract_bark_push`, `_wait_for_bark_retractions` or `_retract_pushes_at_exit`. The others reach it through the tool call, the exit path or the shutdown. Another 87 tests name `refresh_config_from_file`, `retract_task` or `wait_for_retractions`, and 20 name `resolve_external_base_url`. They test the manager, the Bark channel, the Web UI routes and the address, which are other slices. This map does not list them. Each test below has the Rust test that holds the same rule, or the reason that none applies. "Flow" means `tests/mcp_feedback_flow.rs` and "unit" means the module `tests` of `mcp/notifier.rs`.

`tests/test_bark_retract_r1096.py`, class `TestTheServerHelper`:

| Python test | Rust |
| --- | --- |
| `test_it_hands_the_task_to_the_manager` | `a_withdrawal_without_a_timeout_returns_in_async_code_and_is_already_registered` (unit) |
| `test_the_timeout_is_passed_on` | `a_withdrawal_with_a_timeout_waits_for_the_channel` (unit) |
| `test_without_the_notification_module_nothing_happens` | `with_no_bark_channel_a_withdrawal_is_silent_and_the_wait_is_over` (unit). `NOTIFICATION_AVAILABLE` is gone. |
| `test_an_error_does_not_reach_the_caller` | Not applicable, because `retract` returns `()`. The case that can happen is `a_server_that_cannot_be_reached_fails_neither_the_new_task_nor_the_withdrawal`. |
| `test_the_wait_is_handed_to_the_manager_and_its_answer_comes_back` | `the_wait_passes_the_budget_on_and_reports_what_the_channel_says` (unit) |
| `test_without_the_notification_module_there_is_nothing_to_wait_for` | `with_no_bark_channel_a_withdrawal_is_silent_and_the_wait_is_over` (unit) asserts that the wait answers true. |
| `test_an_error_in_the_wait_does_not_reach_the_caller` | Not applicable. A wait that cannot finish answers false: `the_wait_says_no_when_a_withdrawal_is_still_running_at_the_limit`. |

Class `TestTheWaitEndsTheTask`:

| Python test | Rust |
| --- | --- |
| `test_an_answer` | `an_answer_on_the_event_stream_ends_the_wait` (flow, exactly one `retract(id, None)`), `a_call_pushes_at_the_start_and_takes_the_push_back_when_it_is_answered`, scenario `mcp_notify_push_and_retract` |
| `test_a_timeout` | `nobody_answering_closes_the_task_and_returns_the_resubmit_sentence` (flow) |
| `test_a_task_the_web_ui_no_longer_has` | `a_task_the_web_ui_lost_still_takes_the_push_back` |
| `test_a_cancel_by_the_mcp_runner_retracts_before_anything_is_awaited` | `cancelling_the_call_closes_the_task_and_answers_nothing` (flow), `a_cancelled_call_takes_the_push_back`, scenario `mcp_notify_cancel_retracts`. No test pins the order of the withdrawal and the close. |
| `test_a_cancel_of_the_task_retracts_too` | The same tests. A cancel in Rust is the `Cancel` token, and the future of the call is not dropped. |
| `test_the_wait_does_not_wait_for_bark` | scenario `mcp_notify_answer_not_held_by_bark` |

Class `TestTheCancelWindowBeforeTheWait`:

| Python test | Rust |
| --- | --- |
| `test_a_cancel_while_the_push_is_in_flight_retracts_before_it_closes` | scenario `mcp_notify_cancel_while_pushing`. The order of the withdrawal and the close is not pinned. |
| `test_a_cancel_while_the_task_is_being_created_retracts_too` | `cancelling_while_the_task_is_posted_takes_back_the_push_and_closes_it` (flow) |
| `test_a_call_that_reaches_the_wait_leaves_the_retraction_to_the_wait` | `an_answer_on_the_event_stream_ends_the_wait` (flow): the list of withdrawals holds one entry |

Class `TestTheExit`. The tests of `tests/mcp_exit_path.rs` use a notifier that writes down its calls and the fake Web UI.

| Python test | Rust |
| --- | --- |
| `test_the_limits_are_what_the_module_says` | `the_exit_closes_the_tasks_then_takes_back_their_pushes_then_gives_the_lease_back` (each request has 1 s, the wait has at most 1.5 s), `a_push_that_will_not_retract_does_not_hold_the_exit_past_its_budget` (the budget is 1.5 s) |
| `test_every_waiting_task_is_retracted_with_a_timeout` | `the_exit_closes_the_tasks_then_takes_back_their_pushes_then_gives_the_lease_back` |
| `test_it_runs_in_a_daemon_thread_so_that_the_exit_cannot_hang_on_it` | `a_push_that_will_not_retract_does_not_hold_the_exit_past_its_budget`, scenario `mcp_notify_exit_bark_stuck`. The withdrawal runs on a blocking thread, `tokio::time::timeout` gives up on it, and `main` stops the runtime after 200 ms. |
| `test_a_channel_that_hangs_is_waited_for_one_budget_and_no_longer` | `a_push_that_will_not_retract_does_not_hold_the_exit_past_its_budget`, `the_exit_path_stays_in_its_budget_when_the_bark_server_does_not_answer` |
| `test_a_quick_channel_does_not_cost_the_budget` | `the_close_budget_leaves_the_slow_tasks_open_and_the_exit_goes_on` (the exit ends in under 1.2 s) |
| `test_nothing_waiting_means_nothing_to_retract` | `with_no_task_open_the_exit_still_waits_for_the_pushes_in_flight` |
| `test_without_the_notification_module_nothing_is_retracted` | Not applicable, see `NOTIFICATION_AVAILABLE`. |
| `test_a_thread_that_cannot_start_is_not_an_error` | Not applicable. `spawn_blocking` has no failure at the start, and a `JoinError` ends the wait without an error. |
| `test_a_retraction_that_raises_does_not_stop_the_others` | Not applicable, because `retract` cannot raise. `a_server_that_cannot_be_reached_fails_neither_the_new_task_nor_the_withdrawal` is the case that can happen. |
| `test_a_task_the_web_ui_closed_is_retracted_too` | `the_exit_closes_the_tasks_then_takes_back_their_pushes_then_gives_the_lease_back` (both tasks are closed before the withdrawals) |
| `test_the_second_run_finds_nothing_left_to_do_for_closed_tasks` | Not applicable. Python runs the exit path twice, in the hook and in `atexit`. Rust runs it once. |
| `test_the_retractions_already_running_are_waited_for_when_no_task_is_left` | `with_no_task_open_the_exit_still_waits_for_the_pushes_in_flight` |
| `test_the_wait_comes_after_the_retraction_of_the_waiting_tasks` | `the_exit_closes_the_tasks_then_takes_back_their_pushes_then_gives_the_lease_back` (the order of the journal) |
| `test_the_wait_gets_what_is_left_of_the_budget_and_not_a_whole_one` | `a_push_that_will_not_retract_does_not_hold_the_exit_past_its_budget` (a second whole budget would take 3 s), `the_exit_closes_the_tasks_then_takes_back_their_pushes_then_gives_the_lease_back` |
| `test_a_budget_that_the_retraction_used_up_leaves_a_wait_of_nothing` | `a_push_that_will_not_retract_does_not_hold_the_exit_past_its_budget` |
| `test_a_wait_that_runs_out_of_time_is_not_an_error` | `the_wait_says_no_when_a_withdrawal_is_still_running_at_the_limit`, `the_exit_path_stays_in_its_budget_when_the_bark_server_does_not_answer` |
| `test_without_the_notification_module_nothing_is_waited_for` | Not applicable, see `NOTIFICATION_AVAILABLE`. |
| `test_every_run_of_the_exit_path_waits_but_a_stuck_request_costs_one_budget_in_all` | `the_exit_path_stays_in_its_budget_when_the_bark_server_does_not_answer`, scenario `mcp_notify_exit_bark_stuck`. The part about a second and a third run does not apply. |
| `test_a_quick_background_retraction_is_waited_for_and_costs_no_more_than_itself` | `a_withdrawal_without_a_timeout_runs_in_the_background_and_the_wait_sees_it` |

Class `TestOnARealSocket` (the two tests of the server side):

| Python test | Rust |
| --- | --- |
| `test_the_whole_path_from_the_dispatch_to_the_delete` | `a_withdrawal_without_a_timeout_runs_in_the_background_and_the_wait_sees_it`, `a_call_pushes_at_the_start_and_takes_the_push_back_when_it_is_answered`, scenario `mcp_notify_push_and_retract` |
| `test_an_end_before_the_push_is_sent_means_no_push_at_all` | `a_task_that_ended_before_its_push_is_never_pushed` |

`tests/test_notification_off_event_loop_r776.py`:

| Python test | Rust |
| --- | --- |
| `test_ticks_continue_while_a_channel_is_slow` | scenario `mcp_notify_cancel_while_pushing`: the server reads the cancel while the Bark server holds the push |
| `test_the_notification_does_not_run_on_the_loop_thread` | The same scenario. `post_task` runs `new_task` in `spawn_blocking`. |
| `test_the_task_is_still_waited_for_afterwards` | `a_call_pushes_at_the_start_and_takes_the_push_back_when_it_is_answered` |
| `test_cancel_while_the_notification_is_in_flight` | scenario `mcp_notify_cancel_while_pushing` |
| `test_cancel_while_the_task_is_being_created` | `cancelling_while_the_task_is_posted_takes_back_the_push_and_closes_it` (flow) |
| `test_the_error_is_logged_and_the_task_is_still_waited_for` | Not applicable, because `new_task` has no error path. The scenarios `mcp_notify_bark_server_error` and `mcp_notify_bark_error_retried` show a failing server. |
| `test_a_failing_config_refresh_is_handled_the_same_way` | Not applicable. `apply_config` cannot fail. |
| `test_the_handler_sends_through_a_worker_thread` | Reads the Python source. `post_task` does the same with `spawn_blocking`. |
| `test_the_cancellation_guard_hands_the_cleanup_to_its_own_task` | Reads the Python source. `cancel_cleanup` starts the close with `tokio::spawn`. |

`tests/test_bark_click_url_mcp_path_r778.py`. The other three tests of the file are about the warning of the Bark channel, which is the `notify` slice.

| Python test | Rust |
| --- | --- |
| `test_a_configured_external_base_url_is_passed_on` | `a_loopback_address_gives_no_base_url_and_an_explicit_one_wins` (unit), the vectors, scenario `mcp_notify_click_link` |
| `test_a_loopback_only_setup_passes_no_base_url` | The same unit test, scenario `mcp_notify_click_link_loopback` |
| `test_a_failing_resolution_only_drops_the_link` | Not applicable. `external_base_url` returns a string. |
| `test_the_push_carries_the_click_link` | scenario `mcp_notify_click_link` |
| `test_without_an_external_url_the_push_still_goes_out_without_a_link` | scenario `mcp_notify_click_link_loopback` |

`tests/test_bark_options_r1095.py`, class `TestWhatTheServerHandsOver`:

| Python test | Rust |
| --- | --- |
| `test_the_full_prompt_is_in_the_event_only_when_markdown_is_on` | `markdown_adds_the_full_prompt_and_the_address_comes_last`, `the_metadata_names_the_task_and_its_source` (unit), the vectors |
| `test_the_hand_over_stops_at_four_thousand_characters` | `the_full_prompt_is_cut_at_the_limit_in_characters` (unit), the vectors |
| `test_the_summary_is_what_it_was` | `a_long_prompt_is_cut_at_a_hundred_characters_and_marked`, `the_cut_counts_characters_and_not_bytes` (unit), scenario `mcp_notify_multibyte_cut` |
| `test_a_short_prompt_is_handed_over_whole` | `a_short_prompt_is_the_message_as_it_is`, `markdown_adds_the_full_prompt_and_the_address_comes_last` (unit) |
| `test_the_manager_without_the_setting_hands_nothing_over` | `the_metadata_names_the_task_and_its_source` (unit) |
| `test_a_real_manager_and_provider_send_a_push_that_fits` | `the_push_shows_the_start_of_a_long_prompt_and_markdown_holds_all_of_it`, scenario `mcp_notify_markdown_long_prompt` |
| `test_with_markdown_off_the_push_has_none` | `a_new_task_sends_one_push_that_names_the_task`, scenario `mcp_notify_push_and_retract` |

Other files:

| Python test | Rust |
| --- | --- |
| `test_docs_say_what_the_code_does.py`, `test_the_variable_changes_the_push_title_but_not_the_page` | scenario `mcp_notify_title_env_language`. The part about the page belongs to the web slice. |
| `test_docs_say_what_the_code_does.py`, `test_the_mcp_server_sends_the_new_task_notification` | Reads the Python source. `post_task` calls `new_task`, and `new_task_request` builds the request that `send_notification` gets. |
| `test_runtime_texts_say_what_the_code_does.py`, `test_the_architecture_diagram_sends_the_sse_event_before_the_notification` | Reads the Python source and the pages. `post_task` logs `task.notified` and tells the client before it starts the dispatch, and the scenarios record the client message before the push. |
| `test_mcp_side_shows_the_token.py`, `test_the_client_that_closes_waiting_tasks_at_exit_carries_the_hook` | Not about the notifier. It stubs `_retract_pushes_at_exit` and tests the token hook of the close request, which is the `mcp-core` slice. |
| `test_server_functions.py`, `test_notification_available_path` | `the_request_is_an_immediate_send_on_three_channels_that_skips_the_missing_ones`, `a_new_task_sends_one_event_with_the_request_of_the_task` (unit) |
| `test_server_functions.py`, `test_notification_failure` | Not applicable, because the refresh cannot fail. `a_server_that_cannot_be_reached_fails_neither_the_new_task_nor_the_withdrawal` is the nearest case. |
| `test_server_functions.py`, `test_notification_send_returns_none` | `notifications_that_are_off_send_nothing`, `a_task_with_no_channel_to_send_on_sends_nothing` (unit) |
| `test_server_functions.py`, `test_cleanup_all_shutdown_notification_manager` | `after_the_shutdown_no_new_task_is_sent_and_a_withdrawal_does_nothing` (unit) |
| `test_server_functions.py`, `test_cleanup_all_shutdown_notification_manager_failure` | Not applicable. `ManagerNotifier::shutdown` returns `()`. |
| `test_server_functions.py`, `test_notification_send_success`, `test_notification_send_failure` and `test_notification_send_returns_none` of `TestLaunchFeedbackUIExtended` | Not applicable, see the row of `launch_feedback_ui` in the first table. |
| `test_vscode_dispatch_new_task_one_pass_r529.py` (2 tests) | Not applicable. They read the TypeScript of the VS Code extension. |

## Differences that were accepted

- Python registers the desktop and sound channels at the entry of `_start_web_service_locked`, before it spawns. `RegistersChannels` registers after `ensure_running`, and only when the provider keeps a process that it started. A start that fails before it keeps any process (the program is missing, the port is taken) registers nothing in Rust. Python has the channels after such a start. A later call that finds a Web UI that another process started then pushes on the desktop and the speaker in Python, and on Bark only in Rust. No scenario can show this, because the harness starts the Web UI itself. `channels.rs` tests the registration with a scripted provider.
- Python joins the worker threads of the manager when the interpreter ends, with no limit. `ManagerNotifier::shutdown` gives the sends that run 1.5 s, and then the process ends. A push that needs longer to leave while the server exits can be lost. A push is sent before the wait begins, so one is rarely still in flight at the exit.
- `refresh_config_from_file` compares the mtime of the file and the epoch of the config manager. Rust applies the snapshot of the live configuration at each new task. A change that the watcher has not loaded yet is in force for the next task after the load, as in Python.
- `retract(id, None)` polls the withdrawal of the manager once on the thread of the caller, and spawns the rest on the runtime if it did not finish. `NotificationManager::retract_task` has no `await` before the Bark channel registers the withdrawal, so one poll is enough, and a `wait_for_retractions` that follows sees it. A change in the manager that adds an `await` there would move the registration to the runtime. The unit test `a_withdrawal_without_a_timeout_returns_in_async_code_and_is_already_registered` fails when that happens.
- Python runs the exit path twice, in the hook of `cleanup_all` and in `atexit`. The second run costs nothing. Rust runs it once.
- Python takes the push back as the first statement of the clean-up of a cancel, because every `await` of a cancelled handler is cancelled again. Rust has no such rule: a cancel is a token and the clean-up runs to its end. `cancel_cleanup` takes the push back first, and no test pins that order against the close of the task.
- Python gives the exit path a daemon thread so that a stuck request cannot hold the exit. Rust runs the withdrawals on a blocking thread, gives up on it after the budget, and `main` stops the runtime after 200 ms.
- The `except Exception` arms of Python around the refresh, the resolution of the link and the send have no Rust counterpart where the call cannot fail. The functions return a value, and a failing channel logs inside the manager.

## Quirks that were copied

- The message of the push is the first 100 characters of the prompt, and `...` when there are more. A prompt of exactly 100 characters has no dots. The cut can split a letter from the mark that follows it.
- The full prompt for markdown is cut at 4000 characters before the Bark channel cuts it to its byte budget. Only the metadata sees the 4000.
- The id of a push is `aiia-` and the first 32 hex digits of the SHA-256 of the task id.
- A push that the Bark server refused with a 500 is still taken back when the task ends.
- A cancel while the push is in flight sends the delete after the push has gone through, not before.
- A SIGTERM does not stop the notification manager. The end of the input and SIGINT do.
- `skip_unavailable` drops a channel that has no provider. A process that only attaches to a Web UI has no desktop or sound channel.
- The language of the title is `web_ui.language` merged with `AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE`. The language of the page does not change with the variable.
- The notification comes after the log line `task.notified` and the message "Waiting for human feedback", and before the wait begins.
- A loopback address gives no `base_url`, so the push has no link even when `bark_action` is `url`.

## Not done here

- The notification block of `launch_feedback_ui` is not ported. The MCP tool never calls that function, and `api/mcp.md` folds it into `FeedbackService::run`.
- No scenario makes the MCP process start the Web UI and checks the desktop and sound channels, because the harness starts the Web UI. `channels.rs` tests that with a scripted provider.
- No test calls `notify-send` or `osascript`. The scenarios and the tests turn the system and sound channels off.
- The 87 manager tests of the Python suite (`TestTheManager`, `TestTheBackgroundRetraction`, `TestTheLedger` and the others) are the `notify` slice.
