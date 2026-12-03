# Gap-mcp slice: locks for the tests of the MCP server

This page lists, for each of the 15 Python test files of the slice, the locks that run against the Rust crates and the binary, the differences that the locks found, and what stays open. Every file is `covered`, and none is `partial` or `gap`. The rows are in `cutover/judgments.d/gap-mcp.tsv`. The Rust code under test is described in `mcp.md`, `mcp-notifier.md`, `service-client.md` and `service-web.md`. The files follow the order of the rows. The last one, `test_server_functions.py`, has 207 cases and a case map at the end of this page.

Four forms carry the locks. A vector (`contract/vectors/<name>.json`) is recorded from the Python functions, and a Rust test replays it. A scenario (`contract/mcp/<name>.json`) is a recorded MCP conversation that the Rust binary has to answer in the same way. A Rust test (`crates/ai-intervention-agent/tests/`) names the Python tests that it mirrors and makes the same assertion. The Python tests patch the HTTP client, the clock and the process objects, and Rust has none of those seams. So the Rust tests run on a real socket, a real child process or a stand-in that the test steers. A log line is only visible to a Rust test, so a test asserts the level and the words that carry the fact. A case is n/a when the Python test reads the source, checks a Python type, or tests a part of Python that Rust does not have. The reason is written in the row.

## `test_feedback_counters_every_exit_r779.py`

Locks: `rust:crates/ai-intervention-agent/tests/gap_mcp_failures.rs` (35 tests, shared with the next file). All 10 cases run against a real socket that the test steers. A rejected task is a reply of the Web UI with that status. An unreachable Web UI is a port that nothing listens on. A wait that ends in an error is a task that the Web UI reports as completed with an `error`, and a wait with no answer is a task that the Web UI no longer knows. The tests check that each way out of `interactive_feedback` moves the failure count as Python does. One text differs by design: Python shows the text of the injected `ConnectError`, and Rust shows the text of the operating system, which is `Connection refused`.

## `test_feedback_stops_retry_loop_r857.py`

Locks: `gap_mcp_failures.rs` and `mcp:mcp_tools_list`. 47 of the 52 cases are locked. A failed call answers the old reply for the first two failures and an explanation for the third. Loops over all seven failure paths check the reply and the count of each path, and the tests check what clears the count and what leaves it alone. The count is an atomic, and a test shows that no update is lost. The description of the tool, which says what happens after three failures, is held by the golden of `mcp_tools_list`. 5 cases are source forms or test helpers. The header of the test file lists the forms and names the test that shows the behavior behind each of them.

## `test_server_feedback_poll_cadence_r22_1.py`

Locks: `gap_mcp_wait.rs` (30 tests, shared with the next file). 14 cases are locked on the wire or by value. The two intervals are 2 s and 30 s, and they equal the constants of the front end. A wait with no event stream polls at the fast interval, a connected stream makes it wait for the safety net, a stream that ends wakes the poll, and a stream that is slow to open keeps the fast interval until it is open. The poll finds a task that is done when the events are blocked. A completed task and a 404 each take one request. 19 cases are n/a: 12 source invariants (the wire tests lock the cadence that they protect), 3 docstring checks, 3 signature checks and 1 call count of Python helpers.

## `test_web_ui_revived_during_wait_r825.py`

Locks: `gap_mcp_wait.rs`. All 23 cases are locked. A fake Web UI is a real socket. Killing it closes the port, so the next request is refused by the operating system. A hook of the test provider does what the Python stub of the start does: it brings a new Web UI up on the same port unless one lives there already. The tests cover the restart of a dead Web UI and the answer of the restored task, the infinite wait, a task that the new Web UI does not know, the three attempts and the wait that goes on until its timeout, a new budget for each outage, two calls that wait at the same time and start one Web UI, a cancel during a restart that is not swallowed, HTTP errors that do not mean a dead Web UI, and the count of refused polls (two in a row are a blip, an answer in between resets the count, three restart the Web UI, and only a refused connection counts). The Python tests pass the config of the wait to the start and look at it. A Rust provider takes no argument, so the tests check the port that the new Web UI listens on. That is the port that the wait polls. `ConnectTimeout` cannot be made on the wire and is a unit test.

## `test_log_lines_carry_lengths_not_text_r832.py`

Locks: `rust:crates/ai-intervention-agent/tests/gap_mcp_log_lengths.rs` (14 tests). One `tracing` layer is the global subscriber of the test binary and keeps every event of every thread, so a line that the blocking pool writes is seen too. 15 cases are locked by 14 tests: a log line at INFO or above says how long a prompt, an answer or an option is, and never what it says. The launcher case is folded into the test of the tool, because `launch_feedback_ui` is folded into `FeedbackService::run`. 18 cases are n/a: the scan of the Python source and 17 checks of that scan. One difference is by decision. The line of the submit route is English in Rust and has no user agent and no referer (decision `fidelity` of `tasks-write`), so its tests look for the English words that carry the same facts.

## `test_diagnostic_event_log_r40.py`

Locks: `vector:logging_event`, `rust:crates/ai-intervention-agent/tests/gap_mcp_events.rs` (6 tests) and `mcp:mcp_resources_read_info`. 13 cases are held by the vector, which holds values, lines and every code point. The boot line is held by the info scenario, because the info resource lists it as the only entry of the log ring. The harness strips ` python=...` from that line, and the Rust line has no such field, because no Python runs. 3 cases are new Rust tests. 1 case has no Rust form: a dict as the value of an event, which a Rust event does not take. One difference was found and fixed. Python writes two `task.failed` events for the wait stage (`reason=timeout_or_task_lost` and the cut error), and the Rust tool did not. It writes them now, and two of the new tests lock them.

## `test_loopback_requests_ignore_env_proxies_r782.py`

Locks: `rust:crates/ai-intervention-agent/tests/gap_mcp_proxy.rs` (3 tests). A Rust test cannot set a variable of the environment, because `set_var` is unsafe in edition 2024 and the other tests share the process. So the work runs in a child process, which is the test binary started with the proxy variables set. The parent owns a stand-in proxy and a stand-in Web UI and reads what each saw after the child has ended. 4 behavior cases are locked on the wire: the two diagnostic requests (`sse-stats` and `recent-logs`, made by reading the info resource) and the clients (Rust has one client with two constructors, and the child builds it with each of them). Every request reaches the Web UI and the proxy sees nothing of it. A control with a default client goes to the proxy and gets its 502, which shows that the variables take effect in the child. 2 cases are n/a: the scan of the Python source and a test of that scan.

## `test_sse_stats_cache_r54a.py`

Locks: `rust:crates/ai-intervention-agent/tests/gap_mcp_info.rs` (32 tests, shared with the next three files) and `mcp:mcp_resources_read_info`. 10 cases are locked by 9 tests on the wire. The tests ask a real `InfoSource` and count the requests that arrive at a stand-in Web UI. The cache lives one second, and the tests check it at 0.55 s and 1.15 s with real sleeps, because the cache reads `Instant::now()` and has no clock to inject. The first-read case also covers the info resource. 1 case has no Rust form: the cache returns a copy, and an answer is a value in Rust.

## `test_recent_logs_aggregation_r55.py`

Locks: `gap_mcp_info.rs`, `mcp:mcp_resources_read_info` and `vector:logging_ring`. 11 cases are locked: the cache and the merge of the recent lines of this process and of the Web UI. 2 cases have no Rust form. One tests another limit, and the limit is the constant 20, which the query of every request locks. The other tests that the cache returns a copy. The age of the cache is not in the info, as in Python.

## `test_server_info_sse_r50.py`

Locks: `gap_mcp_info.rs`, `vector:service_web_sync` and `mcp:mcp_resources_read_info`. 7 cases are new tests of the `sse_bus` block and its failure modes. 6 debounce cases run on the vector `service_web_sync`, a script of times with the window pinned at 255 and 256 of 1024 s. 2 cases are n/a: the attribute and the type of the debounce lock of the Python module.

## `test_server_info_sorts_logs_with_a_bad_time.py`

Locks: `gap_mcp_info.rs`. Both cases are locked. A time that is null, text, missing, a flag, a list or an object sorts first. NaN and Infinity cannot reach the sort, because Rust does not decode them (decision D1). The whole answer of the Web UI then counts as undecodable and the lines of this process stay. A test locks that outcome.

## `test_prom_histogram_r190.py`

Locks: `vector:system_obs_prom` (400 cases), `vector:mcp_metrics`, `vector:system_obs_render` (161 cases) and `rust:crates/ai-intervention-agent/tests/gap_mcp_metrics.rs` (4 tests). 20 cases are locked. The text of a histogram comes from the first vector. The counters and the buckets after each step come from the second, recorded with the real Python middleware on a scripted clock, with durations on both sides of every bound, 0 and 1e13 ns. The whole text of `/api/system/metrics` comes from the third. The new tests lock what no vector can: that the server files a success, a failure and a cancel with the right status. They run the stdio server over in-memory pipes with a stand-in Web UI. 4 cases have no Rust form: a negative duration (a `Duration` cannot be negative), an unknown status (the status is an enum of two), the snapshot as a deep copy (a value) and a snapshot that fails (it cannot).

## `test_server_cli_argparse.py`

Locks: `rust:crates/ai-intervention-agent/tests/gap_mcp_cli.rs` (12 tests), `mcp:mcp_cli_version` and `mcp:mcp_cli_unknown_argument`. Python calls `server.main(argv)` with `mcp.run` patched. Rust has no such seam, so each test starts the real binary and reads its exit status, stdout and stderr. 18 cases are locked: the program name, `-V` and `--version`, `-h` and `--help` (the usage, `--version` and MCP in the text), exit 2 and the argparse wording for an unknown flag, the stdio server without arguments, and the version of the flag against the version that `initialize` announces. 4 cases have no Rust form: the type of the parser, `main(None)` and the two console script entries of the Python package. One difference was found and fixed. `clap` says `unexpected argument` and `argparse` says `unrecognized arguments`, so `cli::parse` rewords it. The layout of the help stays the one of `clap` (decision `mcp-finish`).

## `test_mcp_side_shows_the_token.py`

Locks: `rust:crates/ai-intervention-agent/tests/gap_mcp_token.rs` (25 tests) and `vector:mcp_urls`. 45 cases are locked. The host rule runs on the hosts of both Python lists, in the form of a URL and in the form of a plain call, and the vector replays it on 400 more hosts. The header is read on the wire at a stand-in Web UI that has a token wall, for a tool call, its poll, its events stream, its close, the close at exit, the lease keeper and both diagnostic fetches. A token that was rotated reaches the next request, between calls, inside a wait and in the keeper. A real Web UI on a LAN address of the machine runs the 7 integration cases. The tests say so and end early when the machine has no such address. 8 cases have no Rust form: 3 scans of the Python source, the hook lists of the sync and async client, the async hook (Rust has one client), the session helper (a Python cache) and a configuration that cannot be read (a value).

## `test_server_functions.py`

Locks: 149 of the 207 cases are locked and 58 are n/a. The cases are numbered in the order of the file, as `ast` walks it. The forms are the vectors `mcp_options`, `mcp_response`, `mcp_urls`, `mcp_prompts`, `mcp_settings`, `service_client`, `service_spawn` and `mcp_notifier`, the scenarios named in the case map, and the Rust tests `gap_mcp_functions.rs` (47 tests), `gap_mcp_wait.rs`, `gap_mcp_service.rs` (20 tests), `service_manager.rs`, `service_client.rs`, `service_real.rs` and `mcp_exit_signals.rs`. `gap_mcp_functions.rs` holds the pure functions, the wait with its close and its retries, and the cases of the launcher and of the tool. They run through the tool call, because `launch_feedback_ui` is folded into `FeedbackService::run`. `gap_mcp_service.rs` holds what the service manager answers and the earlier service tests do not show. A port in it is a real port, and a process is a stand-in that wraps the fake spawner of `service_support`. The stand-in can be slow to let go of its port, unable to be signalled, or deaf to both signals, and the Web UI behind it is real. The other cases of the manager are in `service_manager.rs` and `service_client.rs`. 58 cases are n/a: 6 only check a name, 14 read a cache, a client, a callback or a singleton that Rust does not have, 5 are about the global task queue, 7 about `FeedbackServiceContext`, 10 about the signal handler function and the pipes of a `Popen`, 3 about a loader that raises or a read of the source, 1 about a private helper, 6 about things that cannot fail or are not ported, and 5 about forms that the launcher alone has. No difference of behavior was found, and no product code changed. The lock that no Rust test could give is the class and the code of a `ServiceError`. They do not leave the manager, because the conversion to `WebUiError` keeps the message, so the cases that assert them are locked by the message and by the effects. Python also shows only the message of an exception of the project to the user (`_describe_failure` in `server_feedback.py`).

Four facts of the test setup are worth keeping. The DNS of some machines answers every name through a local proxy, so `bad.host.invalid` resolves and connects. A name that cannot resolve is a name of more than 253 characters, which no resolver takes. `tracing` decides once whether a call site is on, by the subscriber of the thread that reaches it first. A test thread without a subscriber switched a site off for the tests that read lines, and one test lost its info line in a parallel run. So every test of `gap_mcp_service.rs` captures the lines of the manager from its first line. The typed configuration cannot hold a string for `trusted_hosts`, so case 70 goes through `ConfigHandle::update` and the rule of the section (`config/sections.rs`). The "remaining" block of `cleanup_all` cannot be reached from outside in either language, because `terminate_process` always unregisters the process.

One lock is missing outside the file. Removing the two calls of `ManagerNotifier::shutdown` from `serve_stdio_in` fails no test and no scenario. The probe ran `mcp_notifier`, `mcp_server`, `mcp_exit_path`, `mcp_exit_signals`, `service_real` and the 115 MCP scenarios. The effect of `shutdown` is locked by case 140, and the call belongs to the `mcp-notifier` slice.

## Case map of `test_server_functions.py`

Each row names the lock or the reason. A name in the form `vector:name` or `mcp:name` is a vector or a scenario. A name in backticks that ends in `.rs` is a file of `crates/ai-intervention-agent/tests/`, and the names after it are its tests.

| Cases | Python tests | Lock |
| --- | --- | --- |
| 1-5 | `TestValidateInput` | `vector:mcp_options`; `gap_mcp_functions.rs`: `a_normal_message_and_its_options_pass_unchanged`, `an_empty_message_is_valid`, `a_message_over_the_limit_is_cut`, `options_that_are_not_text_are_dropped_and_the_order_stays`, `an_option_over_the_limit_is_cut`, one for each case in this order |
| 6-10 | `TestParseStructuredResponse` | `vector:mcp_response`; `gap_mcp_functions.rs`: `a_standard_answer_gives_text`, `an_answer_with_options_only_gives_text`, `an_answer_with_an_image_gives_the_image_and_text`, `an_empty_answer_is_still_parsed`, `an_answer_in_the_old_format_gives_its_text`, one for each case in this order |
| 11, 12, 16, 19, 35, 36 | the six tests that only check that a name exists or can be called | n/a: each checks a function or the logger by name. Every other test calls the Rust function or the tool. |
| 13-15 | `TestGetTargetHost` | `vector:mcp_urls`; `gap_mcp_functions.rs`: `a_wildcard_address_is_reached_through_localhost`, `an_ordinary_address_stays` |
| 17, 18 | `TestServerConstants` | `gap_mcp_functions.rs`: `the_limits_are_positive_numbers` |
| 20 | `test_interactive_feedback_exists` | `mcp:mcp_tools_list` |
| 21, 22 | `TestContentTypes` | `gap_mcp_functions.rs`: `the_blocks_are_what_the_protocol_calls_text_and_image` |
| 23 | `test_parse_response_only_options` | `vector:mcp_response`; `gap_mcp_functions.rs`: `an_answer_with_options_only_gives_text` |
| 24 | `test_validate_input_unicode` | `vector:mcp_options`; `gap_mcp_functions.rs`: `unicode_text_is_kept` |
| 25-27 | `TestServerParseResponseAdvanced` | `vector:mcp_response`; `gap_mcp_functions.rs`: `newlines_tabs_and_mixed_text_are_kept` |
| 28 | `test_validate_with_empty_options` | `gap_mcp_functions.rs`: `no_options_stay_no_options` |
| 29 | `test_validate_with_none_message` | `gap_mcp_functions.rs`: `a_missing_message_is_refused` |
| 30 | `test_validate_with_numeric_option` | `gap_mcp_functions.rs`: `numbers_are_not_options` |
| 31 | `test_get_feedback_prompts` | `vector:mcp_prompts`; `gap_mcp_functions.rs`: `the_resubmit_prompt_names_the_tool` |
| 32, 33 | `test_parse_structured_response_with_multiple_options`, `..._empty_input` | `vector:mcp_response`; `gap_mcp_functions.rs`: `several_options_are_all_in_the_text`, `an_empty_answer_is_still_parsed` |
| 34 | `test_validate_input_with_special_chars` | `vector:mcp_options`; `gap_mcp_functions.rs`: `special_characters_pass_as_text` |
| 37 | `test_clears_config_cache` | `gap_mcp_service.rs`: `a_change_of_the_configuration_is_seen_by_the_next_call`. Rust reads the configuration at each call, so there is no cache to clear. |
| 38-41, 47, 72, 75-77, 143-147 | caches of the settings, the HTTP clients, the config callbacks and the singleton | n/a: Rust has none of them. One client serves the tool, the manager and the lease keeper, the configuration is read at each call, and the manager is a value that the process owns. The part of `test_cache_hit` that matters is case 37. |
| 42-46 | `TestGetTaskQueue`, `TestShutdownGlobalTaskQueue` | n/a: Python keeps the queue in a global that `get_task_queue` returns. In Rust the application state owns the queue and builds it once (`tasks.md`). |
| 48, 52-54, 56, 62 | `register_process`, `is_process_running`, a terminate of a process that ended, `get_status` | `gap_mcp_service.rs`: `a_started_process_is_listed_until_it_ends` |
| 49 | `test_get_process_not_found` | n/a: the registry is private in Rust. `status()` shows it, and case 48 reads it. |
| 50 | `test_unregister_process` | `service_manager.rs`: `the_web_ui_stays_while_another_process_holds_a_lease`: the process leaves the registry and is not signalled. |
| 51, 59 | `test_unregister_nonexistent`, `test_terminate_not_registered` | `service_manager.rs`: `terminating_an_unknown_name_is_a_success_that_does_nothing` |
| 55, 134 | `test_is_process_running_poll_exception`, `test_terminate_process_outer_exception` | `gap_mcp_service.rs`: `a_process_that_cannot_be_polled_is_not_running_and_is_not_signalled` |
| 57 | `test_terminate_graceful` | `gap_mcp_service.rs`: `a_running_process_is_asked_once_to_end_and_is_not_killed` |
| 58 | `test_terminate_force_kill` | `service_manager.rs`: `a_process_that_ignores_sigterm_is_killed` |
| 60, 139, 142 | `cleanup_all` with processes, with errors, with a `terminate_process` that raises | `gap_mcp_service.rs`: `cleanup_stops_every_process_and_names_the_one_it_could_not_stop` |
| 61 | `test_cleanup_all_empty` | `service_manager.rs`: `a_process_that_only_used_a_web_ui_has_nothing_to_clean` |
| 63, 64, 128-133, 135, 136 | the signal handler function and the closing of the pipes of a `Popen` | n/a: Rust has no handler function and no pipes. The exits on SIGTERM and SIGINT are in `mcp/server.rs`, and the effects are locked by `mcp:mcp_signal_term`, `mcp:mcp_signal_term_open_task`, `mcp_exit_signals.rs`, `mcp_exit_path.rs` and `service_real.rs`. |
| 65, 67 | `test_graceful_shutdown_timeout`, `test_force_shutdown_timeout` | `gap_mcp_service.rs`: `a_process_that_ignores_both_signals_fails_the_stop_when_the_waits_are_over` |
| 66 | `test_graceful_shutdown_exception` | `gap_mcp_service.rs`: `a_refused_request_to_end_is_followed_by_a_kill` |
| 68 | `test_force_shutdown_exception` | `gap_mcp_service.rs`: `a_process_that_cannot_be_signalled_fails_the_stop_and_is_forgotten` |
| 69 | `test_load_config_success` | `vector:mcp_settings` |
| 70 | `test_trusted_hosts_non_list_falls_back_to_empty` | `gap_mcp_service.rs`: `trusted_hosts_that_are_not_a_list_are_empty`. The typed configuration cannot hold a string there, so the test goes through the rule of the section. |
| 71, 73, 74 | a read of the source, and a loader that raises | n/a: the first reads the source of a Python function. The loader cannot fail in Rust, because `ConfigHandle::snapshot` returns a value. A value that is not usable is a `SettingsError`, which `vector:mcp_settings` holds. |
| 78 | `test_invalid_port` | `service_client.rs`: `a_port_out_of_range_is_refused_and_named` |
| 79, 148 | `test_dns_failure`, `test_unexpected_exception_returns_false` | `gap_mcp_service.rs`: `a_name_that_does_not_resolve_is_not_running` |
| 80, 81 | `test_connection_success`, `test_connection_refused` | `service_client.rs`: `a_listening_port_is_running_and_a_closed_one_is_not` |
| 82 | `test_socket_oserror_fallback` | `gap_mcp_service.rs`: `an_address_that_refuses_is_followed_by_the_next_one` |
| 83 | `test_port_not_listening` | `service_client.rs`: `a_dead_port_gets_no_http_request` |
| 84, 85 | `test_health_ok`, `test_health_non_200` | `vector:service_client` (verdict); `service_client.rs`: `the_health_check_wants_the_answer_of_this_service` |
| 86, 149 | `test_request_exception`, `test_unexpected_exception` | `gap_mcp_service.rs`: `a_health_request_that_breaks_is_not_healthy` |
| 87-99, 150 | `TestUpdateWebContent`, `test_400_with_non_dict_json` | `vector:service_client` (update and failures); `service_client.rs`: `the_update_posts_json_to_the_update_route_with_the_key_order_of_python` |
| 151 | `TestUpdateWebContentDeep::test_unexpected_exception` | n/a: `transport_failure` has no arm for an unknown error. Every failure of a request is one of the kinds that `vector:service_client` (failures) holds. |
| 100, 101 | `test_task_completed`, `test_task_404_returns_resubmit` | `gap_mcp_wait.rs`: `a_completed_task_is_returned_after_one_request`, `a_404_returns_the_resubmit_prompt_after_one_request` |
| 102, 107 | `test_timeout_returns_resubmit`, `test_timeout_path_calls_close_endpoint` | `gap_mcp_functions.rs`: `a_wait_that_runs_out_returns_the_resubmit_text_and_closes_the_task_once` |
| 103-106 | `test_request_exception_continues`, `test_non_200_continues`, `test_invalid_json_continues`, `test_non_dict_response_continues` | `gap_mcp_functions.rs`: `a_request_that_breaks_does_not_end_the_wait`, `an_answer_with_another_status_does_not_end_the_wait`, `an_answer_that_is_not_json_does_not_end_the_wait`, `an_answer_that_is_not_an_object_does_not_end_the_wait`, one for each case in this order |
| 108-110 | `TestGhostTaskCleanupOnTimeout`, the first three after the timeout | `gap_mcp_functions.rs`: `a_task_that_was_answered_is_not_closed`, `a_task_that_the_web_ui_lost_is_not_closed`, `a_close_that_fails_does_not_change_what_the_wait_returns`, one for each case in this order |
| 111 | `test_close_orphan_helper_reraises_cancelled_error` | n/a: the helper is private. The nearest locks are `mcp_feedback_flow.rs`: `cancelling_the_call_closes_the_task_and_answers_nothing` and the scenarios `mcp:mcp_call_cancelled`, `mcp:mcp_call_cancel_at_once` and `mcp:mcp_call_cancel_unknown`. |
| 112-116 | `TestRetryFetchBeforeClose`, `TestRetryBackoffSequence` | `gap_mcp_functions.rs`: `a_503_while_polling_does_not_close_a_task_that_is_answered_next`, `a_retry_that_still_finds_no_answer_closes_the_task`, `an_answer_that_is_there_at_once_is_fetched_once_and_nothing_is_retried`, `an_answer_that_comes_back_during_the_retries_is_returned_and_the_task_stays`, `the_pauses_before_the_retries_start_at_zero_and_grow`, one for each case in this order |
| 117-122, 207 | `TestFeedbackServiceContext`, `test_launch_delegates` | n/a: `FeedbackServiceContext` is a context manager that only tests used (`mcp.md`). Rust has none, and the launcher is folded into `FeedbackService::run`. |
| 123 | `TestCleanupServices::test_success` | `service_manager.rs`: `the_web_ui_that_this_process_started_is_stopped_at_the_end` |
| 124 | `test_exception_suppressed` | n/a: `ManagedWebUi::cleanup` returns `()`. Case 60 is the nearest: a process that cannot be stopped does not stop the rest. |
| 125 | `TestMain::test_normal_exit` | `mcp:mcp_lifecycle`; `service_real.rs`: `the_server_starts_the_web_ui_when_none_runs_and_ends_it_at_the_end` |
| 126 | `TestMain::test_keyboard_interrupt` | `mcp_exit_signals.rs`: `sigint_closes_the_waiting_task_and_ends_the_server_with_zero` |
| 127 | `TestMain::test_retry_then_exit` | n/a: the retry loop of `main` is not ported. Python restarts `mcp.run` up to three times with a back-off after an exception, and the Rust server does not raise (`mcp.md`, Quirks). |
| 137 | `test_wait_for_port_release_eventually` | `gap_mcp_service.rs`: `a_start_that_timed_out_waits_for_the_port_to_be_let_go` |
| 138 | `test_wait_for_port_release_timeout` | `gap_mcp_service.rs`: `a_port_that_is_never_let_go_is_waited_for_only_so_long` |
| 140 | `test_cleanup_all_shutdown_notification_manager` | `gap_mcp_service.rs`: `the_end_of_a_run_closes_the_channels_and_a_second_end_does_nothing` |
| 141 | `test_cleanup_all_shutdown_notification_manager_failure` | n/a: `ManagerNotifier::shutdown` returns `()`. The second end in the test of case 140 is the nearest. |
| 152, 170, 171 | `test_already_running_via_health_check`, `test_health_check_pass_skips_port_check`, `test_already_running` | `service_manager.rs`: `uses_a_web_ui_that_runs_and_takes_a_lease_on_it`: a Web UI on the port is used, the port is not tried, and nothing is started. |
| 153 | `test_already_running_via_process_manager` | `gap_mcp_service.rs`: `a_registered_process_that_runs_is_used_when_no_web_ui_answers` |
| 154 | `test_web_ui_path_not_found` | n/a: Python checks that the script `web_ui.py` is there. Rust starts its own binary. Case 156 is the failure to start. |
| 155 | `test_success_start` | `service_manager.rs`: `starts_a_web_ui_when_none_runs`; `mcp:mcp_call_web_ui_absent` |
| 156-159 | `test_popen_file_not_found`, `test_popen_permission_error`, `test_popen_generic_error_service_already_running`, `test_popen_generic_error_service_not_running` | `service_manager.rs`: `a_program_that_is_not_there_is_file_not_found`, `a_program_that_may_not_run_is_permission_denied`, `a_start_error_is_forgiven_when_a_web_ui_answers_after_all`, `any_other_start_error_is_start_failed`, one for each case in this order |
| 160 | `test_health_check_timeout_raises` | `service_manager.rs`: `a_process_that_never_listens_is_a_start_timeout_and_is_stopped`; `gap_mcp_service.rs`: `a_start_that_timed_out_waits_for_the_port_to_be_let_go` |
| 161 | `test_health_check_timeout_cleanup_failure` | `gap_mcp_service.rs`: `a_process_that_cannot_be_stopped_does_not_change_the_timeout` |
| 162 | `test_notification_init_success` | `gap_mcp_service.rs`: `a_process_that_started_a_web_ui_has_the_channels_and_one_that_attached_has_none` |
| 163 | `test_notification_init_failure` | n/a: the registration of the channels cannot fail. `ManagerNotifier::register_channels` returns `()`. |
| 164, 165, 167 | `TestIsPortAvailable`, the unbound, the bound and the invalid host | `vector:service_spawn` |
| 166 | `test_returns_false_for_privileged_port_when_unprivileged` | `gap_mcp_service.rs`: `a_privileged_port_is_not_available_to_a_user` |
| 168, 169 | `TestStartWebServicePortInUse` | `service_manager.rs`: `a_foreign_program_on_the_port_is_a_port_in_use_error`; `mcp:mcp_call_web_ui_foreign`. The code `port_in_use` does not leave the manager, so the tests read the message and that nothing was started. |
| 172 | `test_uses_provided_async_client` | n/a: Rust has no client argument and no client to look up, because one `WebClient` serves every call. |
| 173 | `test_health_fail_starts_service` | `gap_mcp_service.rs`: `a_health_check_that_breaks_leads_to_a_start` |
| 174, 188 | `test_success_flow`, `test_success_structured_response` | `gap_mcp_functions.rs`: `an_answer_with_text_and_options_comes_back_as_text` |
| 175-177, 186, 194, 195, 201, 205 | a task that the Web UI refuses, with a body that is a dict, not a dict, not JSON, with text and without | `gap_mcp_functions.rs`: `a_refused_task_gives_the_resubmit_text_whatever_the_body_says` |
| 178, 196 | `test_api_connection_error`, `test_add_task_connection_error` | `gap_mcp_functions.rs`: `a_web_ui_that_cannot_be_reached_gives_the_resubmit_text` |
| 179, 180, 187 | the notification block of `launch_feedback_ui` | n/a: the block is not ported. The tool never calls the launcher, and `mcp-notifier.md` maps the tests of the push to the tool. |
| 181, 199 | `test_task_error_result`, `test_task_error_returns_resubmit` | `gap_mcp_functions.rs`: `an_answer_that_is_an_error_gives_the_resubmit_text` |
| 182 | `test_value_error` | `gap_mcp_functions.rs`: `a_message_that_is_not_text_is_refused`; `mcp:mcp_tool_bad_arguments` |
| 183, 184, 200 | `test_file_not_found`, `test_generic_exception`, `test_generic_exception_returns_resubmit` | `gap_mcp_functions.rs`: `a_web_ui_that_cannot_be_started_gives_the_resubmit_text` |
| 185 | `test_timeout_ensures_minimum` | `vector:mcp_settings` (the backend timeout); `mcp:mcp_call_timeout` |
| 189 | `test_reuses_async_client_for_health_check_and_task_post` | `gap_mcp_functions.rs`: `a_call_asks_the_provider_once_and_posts_the_task_once` |
| 190 | `test_success_text_only_result` | `gap_mcp_functions.rs`: `an_answer_that_is_only_text_is_shown_as_it_is` |
| 191 | `test_success_legacy_format` | `gap_mcp_functions.rs`: `an_answer_in_the_old_format_is_shown` |
| 192, 206 | `test_success_fallback_dict`, `test_fallback_dict_with_text_field` | `gap_mcp_functions.rs`: `an_answer_with_unknown_keys_is_still_text` |
| 193 | `test_success_string_result` | `gap_mcp_functions.rs`: `an_answer_that_is_a_string_is_still_text` |
| 197 | `test_notification_available_path` | `vector:mcp_notifier` (channels and `skip_unavailable`) |
| 198 | `test_notification_failure` | n/a: the refresh of the notification settings cannot fail in Rust. `mcp-notifier.md` names the nearest case. |
| 202 | `test_success_with_images` | `gap_mcp_functions.rs`: `an_answer_with_an_image_gives_the_image_first_and_one_text` |
| 203 | `test_notification_send_returns_none` | `mcp:mcp_notify_bark_off`: a call with the push off ends as any other. |
| 204 | `test_long_message_truncated_for_notification` | `vector:mcp_notifier` (the cut at 100 characters); `mcp:mcp_notify_markdown_long_prompt`; `mcp:mcp_notify_multibyte_cut` |
