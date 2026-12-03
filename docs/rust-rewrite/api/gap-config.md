# Test gaps: config

Slice `gap-config`, branch `rust-rewrite-gap-config`. The slice adds almost no public API. It closes the test gaps of 13 Python test files (717 cases) that the config manager, the config paths, the file writes and the Web UI config depend on.

A lock is a vector (`contract/vectors/config_*`, recorded on the Python code and replayed by a Rust test), a Rust test in `crates/*/tests/` that names the Python tests it locks, or a scenario. Four scenarios are new (`config_web_ui_*`), and their goldens are recorded on the Python oracle. A case is `n/a` only when it reads Python sources, patches Python internals that Rust does not have, or tests an API that the port dropped. Where a source test states a behavior, a Rust test checks the behavior. The rows are in `cutover/judgments.d/gap-config.tsv`.

Three code changes came out of the work, all in `config/paths.rs`.

- `paths::is_absent_on(error, platform)` and `paths::examination_problem_on(error, platform)` take the platform as an argument, so the errno table of Windows is tested on any host. `paths::is_absent` keeps the old rule for the running host.
- `paths::config_file_from_env_override_with(text, name, ctx, examine)` takes the check of the path as a function. A test can make the check fail without a file system that fails.
- The two warnings of the config path and the legacy advice (`rm -rf` with a shell-quoted directory) use the texts of Python.

## `test_web_ui_config.py`

Locks: the section validators (`vector:config_sections`, `vector:config_network`), the mDNS helpers and lifecycle (`vector:mdns_utils`, `vector:mdns_lifecycle`, `mdns_real.rs`), the access rules (`vector:web_access`), the countdown sync and the run method (`vector:service_web_sync`, `vector:service_web_run`), the templates (`vector:pages_templates`), the `/api/config` states (`vector:misc_routes`, `misc_config_*` scenarios, `misc_routes.rs`) and the answers to an `AIAgentError` (`web_agent_errors.rs`). The file is `covered`. This run named the route cases one by one, 67 of 247, in the two tables below. Four new scenarios (`config_web_ui_tasks`, `config_web_ui_submit_explicit`, `config_web_ui_static`, `config_web_ui_notify`) send the requests of 44 of the 47 rows, with the body of the Python test, to the Python oracle and to the Rust server. Three rows use a scenario of another slice that sends the same request (`misc_close_default`, `webcore_access_blocked_ips`, `misc_config_single_question`). The Lottie row uses one of each. `config_web_ui_cases.rs` reads the answer that the oracle gave and makes the assertion of the Python test, so a row fails when a scenario records something else than the test checks. No difference between the two servers turned up. The other 180 cases (validators, mDNS, access rules, countdown sync, run method, templates, `AIAgentError` answers) were judged by class in earlier runs and were not replayed again. About 45 of the 247 are n/a: the generation token, `get_project_version`, the double-checked lock, the lazy network_security load, the module-level sync hooks that mocks drive, the signature compat of the mDNS register call, and the source-text and duck-typing checks. Each n/a case among the 67 has its reason in the second table.

Cases that send a request. Every row is checked by `the_recorded_answers_make_the_assertions_of_the_python_tests`.

| Python case | Scenario / step | Assertion on the oracle answer |
| --- | --- | --- |
| `TestWebUIFinalPush::test_index_content_type` | `config_web_ui_static` / `index` | status 200, header content-type has text/html |
| `TestWebUIFinalPush::test_api_tasks_json` | `config_web_ui_tasks` / `final_push_list` | status 200, header content-type has application/json |
| `TestWebUIFinalPush::test_notification_config_update_sound` | `config_web_ui_notify` / `update_sound` | status 200 |
| `TestWebUIFinalPush::test_notification_config_update_web` | `config_web_ui_notify` / `update_web` | status 200 |
| `TestWebUITaskManagement::test_create_task_via_api` | `config_web_ui_tasks` / `task_mgmt_create` | status one of 200, 400 |
| `TestWebUITaskManagement::test_get_task_by_id` | `config_web_ui_tasks` / `task_mgmt_get` | status one of 200, 404 |
| `TestWebUITaskManagement::test_delete_task` | `config_web_ui_tasks` / `task_mgmt_delete` | status 405 |
| `TestWebUIStaticResources::test_favicon` | `config_web_ui_static` / `favicon` | status one of 200, 204, 404, 302 |
| `TestWebUIStaticResources::test_static_images` | `config_web_ui_static` / `static_image` | status one of 200, 404 |
| `TestWebUIStaticResources::test_robots_txt` | `config_web_ui_static` / `robots` | status one of 200, 404 |
| `TestWebUIErrorHandling::test_404_error` | `config_web_ui_static` / `not_found` | status 404 |
| `TestWebUIErrorHandling::test_invalid_json` | `config_web_ui_tasks` / `error_invalid_json` | status one of 400, 500 |
| `TestWebUIErrorHandling::test_missing_required_fields` | `config_web_ui_tasks` / `error_missing_fields` | status one of 400, 500 |
| `TestWebUIMultipleTasks::test_create_multiple_tasks` | `config_web_ui_tasks` / `multi_create_0` to `multi_create_4` | status one of 200, 400 |
| `TestWebUIMultipleTasks::test_list_multiple_tasks` | `config_web_ui_tasks` / `multi_list` | status 200, key `/tasks` |
| `TestWebUIHealthAPI::test_health_check` | `config_web_ui_notify` / `health` | status 200, key `/status` |
| `TestWebUIHealthAPI::test_health_check_content_type` | `config_web_ui_notify` / `health` | header content-type has application/json |
| `TestWebUINotificationConfigAPI::test_get_notification_config` | `config_web_ui_notify` / `read_before` | status 200, the body is an object |
| `TestWebUINotificationConfigAPI::test_get_notification_config_fields` | `config_web_ui_notify` / `read_before` | `/status` is "success", `/config` is an object |
| `TestWebUIFeedbackPromptsAPI::test_get_feedback_prompts` | `config_web_ui_notify` / `prompts` | status 200, the body is an object |
| `TestWebUIFeedbackAPI::test_get_feedback` | `config_web_ui_tasks` / `feedback_get` | status 200, `/status` is "waiting", `/feedback` is null |
| `TestWebUITaskActivateAPI::test_activate_nonexistent_task` | `config_web_ui_tasks` / `activate_missing` | status 400 |
| `TestWebUITaskActivateAPI::test_activate_task` | `config_web_ui_tasks` / `activate_it` | status one of 200, 400, 404 |
| `TestWebUITaskSubmitAPI::test_submit_nonexistent_task` | `config_web_ui_tasks` / `submit_missing_task` | status one of 404, 400 |
| `TestWebUITaskSubmitAPI::test_task_submit_invalid_selected_options_returns_400` | `config_web_ui_tasks` / `submit_bad_options`; `config_web_ui_tasks` / `submit_bad_options_task_after` | status 400; `/task/status` is "pending" |
| `TestWebUITaskSubmitAPI::test_generic_submit_respects_explicit_task_id` | `config_web_ui_submit_explicit` / `submit_explicit`; `config_web_ui_submit_explicit` / `active_after_explicit`; `config_web_ui_submit_explicit` / `pending_after_explicit` | status 200; `/task/status` is "active"; `/task/status` is "completed", `/task/result` is `{"user_input": "定向提交", "selected_options": [], "images": []}` |
| `TestWebUITaskSubmitAPI::test_generic_submit_missing_explicit_task_id_returns_404` | `config_web_ui_submit_explicit` / `submit_missing`; `config_web_ui_submit_explicit` / `active_after_missing` | status 404; `/task/status` is "active", `/task/result` is null |
| `TestWebUIUpdateAPI::test_update_content` | `config_web_ui_tasks` / `update_content` | status one of 200, 400, 404 |
| `TestWebUIStaticResourcesAPI::test_fonts_endpoint` | `config_web_ui_static` / `font` | status one of 200, 404 |
| `TestWebUIStaticResourcesAPI::test_icons_endpoint` | `config_web_ui_static` / `icon` | status one of 200, 404 |
| `TestWebUIStaticResourcesAPI::test_sounds_endpoint` | `config_web_ui_static` / `sound` | status one of 200, 404 |
| `TestWebUICloseAPI::test_close_endpoint` | `misc_close_default` / `close` | status one of 200, 400, 404, 500 |
| `TestWebUIAdvancedAPIs::test_api_submit_with_options` | `config_web_ui_tasks` / `advanced_submit_options` | status one of 200, 400, 404 |
| `TestWebUIAdvancedAPIs::test_api_submit_with_images` | `config_web_ui_tasks` / `advanced_submit_images` | status one of 200, 400, 404 |
| `TestWebUIAdvancedAPIs::test_api_config_get` | `config_web_ui_notify` / `page_config` | status one of 200, 404 |
| `TestWebUIAdvancedAPIs::test_static_html` | `config_web_ui_static` / `index` | status 200, lowered body has "html" |
| `TestWebUINotificationAPIs::test_update_all_notification_settings` | `config_web_ui_notify` / `update_all` | status 200 |
| `TestWebUINotificationAPIs::test_update_bark_settings` | `config_web_ui_notify` / `update_bark` | status 200 |
| `TestAPIRouteBranches::test_health_endpoint` | `config_web_ui_notify` / `health` | status 200, `/status` is "ok" |
| `TestStaticCacheHeaders::test_js_with_version_param` | `config_web_ui_static` / `script_with_version` | header cache-control has immutable on a 200 |
| `TestStaticCacheHeadersExtended::test_css_without_version` | `config_web_ui_static` / `style_without_version` | header cache-control has 86400 on a 200 |
| `TestStaticCacheHeadersExtended::test_lottie_cache` | `config_web_ui_static` / `lottie`; `static_locales_lottie` / `hourglass-head-none` | header cache-control has 2592000 on a 200; status 200, header cache-control has 2592000 |
| `TestIpDeniedAbort403::test_denied_ip_gets_403` | `webcore_access_blocked_ips` / `via_not_allowed` | status 403 |
| `TestIndexRenderTemplate::test_index_renders_html` | `config_web_ui_static` / `index` | status 200, body has "AI Intervention Agent", body has "main.css" |
| `TestIndexRenderTemplate::test_index_contains_csp_nonce` | `config_web_ui_static` / `index` | body lacks "{{ csp_nonce }}", body has "nonce=" |
| `TestIndexRenderTemplate::test_index_version_rendered` | `config_web_ui_static` / `index` | body lacks "{{ version }}" |
| `TestSingleTaskPromptHtmlIsEmpty::test_the_server_sends_the_prompt_as_text_and_no_html` | `misc_config_single_question` / `get` | status 200, `/prompt` is "Pick **one** ✅", `/prompt_html` is "" |

Cases that need another lock, or have none. The first two make the route fail, and the vector `config_web_ui_failure` holds the answer of Python for two different errors.

| Python case | Lock, or why n/a |
| --- | --- |
| `TestAPIRouteBranches::test_config_exception_returns_500` | `config_web_ui_failure.rs`: a clock that panics stands for the exception. Status 500 and the whole empty page, as recorded. |
| `TestApiConfigBranches::test_config_error_includes_empty_option_defaults` | Same test: `predefined_options_defaults` is `[]` in the recorded body. |
| `TestApiConfigBranches::test_active_task_returned` | `misc_config_tasks` / `active_task` (task `cfg-1`, defaults `[true, false]`), `vector:misc_routes`, and `misc_routes.rs::an_active_task_is_shown_with_the_clock_readings_of_the_answer`. |
| `TestApiConfigBranches::test_active_task_receives_route_monotonic_snapshot` | `vector:misc_routes` (the recorder freezes both clocks) and the same Rust test: the countdown comes from the monotonic reading, `server_time` from the wall clock. The call list of the mock task is n/a. |
| `TestApiConfigBranches::test_active_task_missing_option_defaults_returns_empty` | `misc_config_tasks` / `next_task` (defaults `[]`) and `misc_routes.rs::a_task_without_options_shows_null_and_no_loop_fields`. The deleted attribute is n/a, because a Rust task always has the field. |
| `TestApiConfigBranches::test_auto_activate_pending_task` | `vector:misc_routes` (its fake queue records the tasks that the route made active) and `misc_config_tasks` / `next_task`. |
| `TestApiConfigBranches::test_all_tasks_completed` | `misc_config_tasks` / `all_done` (no task id, no content, defaults `[]`) and `misc_routes.rs::the_next_task_is_shown_after_the_active_one_was_answered_and_then_the_empty_page`. |
| `TestApiConfigBranches::test_single_task_mode_fallback` | `misc_config_single_question` / `get` and `misc_routes.rs::the_single_question_shows_what_the_process_was_started_with`. |
| `TestApiConfigBranches::test_single_task_mode_non_explicit_timeout` | `misc_config_countdown_*`, `misc_config_hot_reload` and `misc_routes.rs::the_single_question_follows_the_countdown_setting_until_a_caller_names_one`. |
| `TestApiConfigBranches::test_single_task_mode_missing_option_defaults_returns_empty` | n/a. The Python test builds an object that skipped `__init__`. A Rust `SingleTask` always holds the list. |
| `TestApiConfigBranches::test_single_task_mode_config_read_fails` | n/a. Python makes the read of the countdown setting raise and keeps the last value. The Rust route reads a loaded `Config` value, and that read cannot fail. |
| `TestApiConfigBranches::test_task_predefined_options_defaults_missing_attr_returns_empty` | n/a. Duck typing on an object with no such attribute. A task without defaults shows `[]`, as the row for `test_active_task_missing_option_defaults_returns_empty` says. |
| `TestApiConfigBranches::test_task_predefined_options_defaults_existing_value_reused` | n/a. The test asserts that Python returns the same list object. |
| `TestApiConfigBranches::test_task_remaining_time_no_arg_compatibility` | n/a. A task whose method takes no argument. |
| `TestApiConfigBranches::test_api_config_option_defaults_do_not_use_eager_list_fallbacks` | n/a. It reads the source text of `web_ui.py`. |
| `TestApiConfigBranches::test_api_config_taskqueue_remaining_time_uses_monotonic_snapshot` | n/a. It reads source text. The behavior is the one of `test_active_task_receives_route_monotonic_snapshot`. |
| `TestApiConfigBranches::test_api_config_auto_activate_uses_first_incomplete_helper` | n/a. It reads source text. The behavior is the one of `test_auto_activate_pending_task`. |
| `TestIndexRenderTemplate::test_template_not_found_returns_500` | n/a. The page template is embedded in the binary (`assets/embedded.rs`), so it cannot be missing. |
| `TestShutdownServer::test_shutdown_sends_sigint` | n/a. Python signals its own process. Rust asks for a graceful stop in `AppState::shutdown_server`. `web_stop_signals.rs::sigterm_and_sigint_ask_the_server_to_stop_and_the_ask_is_kept` locks the stop on both signals. |
| `TestShutdownServer::test_shutdown_sends_sigterm_when_sigint_is_ignored` | n/a, for the same reason. The 0.5 second delay after the close answer is locked by `misc_routes.rs::the_server_stops_half_a_second_after_the_close_answer`. |

## `test_config_manager.py`

Locks: `vector:config_manager` (476 scenarios), `vector:config_paths`, `vector:config_netsec`, `vector:config_sections`, `vector:config_toml`, `vector:config_toml_edits`, `vector:config_misc`, the new `vector:config_jsonc` (1117 texts through `parse_jsonc`, replayed by `vectors_config_jsonc.rs`), and the Rust tests for the pause, the threads, the watcher, the log lines and the first-run fallback. No difference found in `parse_jsonc`. About 36 cases are n/a: the `ReadWriteLock` class (9), the section cache and its counters (14), `get_config` and the global manager (5), and branches that only a mock can raise (8). The case `test_first_write_fails_then_fallback_succeeds` was open, and the earlier note on it was wrong. The Python test opens a `config.json` path and patches `shutil.copy2`. Python never calls that function, because only a TOML path copies the template, and it copies with `copyfile`. So the test checks that a JSON path gets the default values as JSON text. `config_first_run_fallback.rs::a_json_path_gets_the_default_values_as_json_text` checks that, with the mode `0600` and the left-out `network_security` section. The vector `config_manager` (scenario `start_missing_json`) records the bytes and the mode. Rust already wrote the JSON text after a failed first write, as Python does. One path has no twin: a TOML path whose template copy fails and whose JSON write then works. Python needs a template that cannot be read. The port embeds the template, so that read cannot fail. The file is `covered`.

## `test_bind_interface_defaults_to_loopback_r918.py`

Locks: the vectors of the host rule, `config_bind_interface.rs`, and the new `config_bind_interface_docs.rs`. The docs test reads the README files, the guides, the template and `web --help` and fails when one of them gives `0.0.0.0` as the default. The case that read `scripts/manual_test.py` is n/a because the script is removed. `web --help` replaces it. The file is `covered`.

## `test_atomic_write_single_home_r844.py`

Locks: `config_atomic_write.rs` and `config_owner_only.rs`, which check the one home of the write and the order of its calls through the seam of `files.rs`. The file is `covered`.

## `test_files_with_secrets_are_owner_only_r827.py`

Locks: `config_owner_only.rs` for the modes on first run, save, backup and JSON fallback, and `config_first_run_fallback.rs` for the fallback file. The cases about template files of the Python package are n/a. The file is `covered`.

## `test_config_file_override_unusable_r793.py`

Lock: `config_file_override.rs` (21 tests: the errno table per platform, the warning text, unreadable directories, a name that is too long, `~no_such_user`, a real process that prints its config path). Difference found: Rust had no verdict function by platform and no seam for the check, so the Windows cases had no form. Both exist now. The file is `covered`.

## `test_unparseable_config_logs_one_line.py`

Lock: `config_unparseable_logs.rs` (14 tests that capture the `tracing` lines). Three kinds of damage and an unreadable file give one `ERROR` line without a traceback field, a `DEBUG` line with it, a `WARN` line that says the file is not rewritten, defaults in memory and the file bytes unchanged. Difference found: the Rust lines were English. The lines that the troubleshooting guide quotes now carry the Python text. The file is `covered`.

## `test_file_watcher.py`

Lock: `config_watcher.rs` on a gated pace. It covers start, stop, an edit seen once, two edits in one interval, our own write not seen again, a deleted file, a failing stat, a start on an unreadable file, and the wait of two seconds between looks. One case that patches a thread class is n/a. The file is `covered`.

## `test_exit_leaves_an_unchanged_file_alone_r1005.py`

Lock: `config_exit_leaves_file_alone.rs` (13 tests). It compares inode, time and bytes before and after the exit for a short file, a file from an older version, a real process, pending keys with and without a timer, and a change made with `save=false`. It reads the two guides that promise this. The file is `covered`.

## `test_atomic_write_windows_busy_file.py`

Lock: `config_atomic_write.rs`. The retry of a busy target runs through the seam with a Windows platform value, so Linux and macOS hosts test it. No difference found. The file is `covered`.

## `test_file_watcher_keeps_one_thread_r1120.py`

Lock: `config_watcher.rs`. A callback that starts the watcher again from inside a change leaves one watcher. Stop before the first look and the wait between two looks are tested. The file is `covered`.

## `test_legacy_config_advice_is_quoted_r1051.py`

Lock: `config_legacy_advice.rs` (4 tests, with a shell word splitter that reads the advice back). Difference found: the Rust warning had no `rm` advice and no quoting. It has both now. The file is `covered`.

## `test_reset_feedback_config_parity.py`

Lock: `config_reset_feedback_parity.rs` and the two reset scenarios. The keys and the values of the reset answer match the feedback section model and the section that a manager holds. The file is `covered`.

## Quirks

- `parse_jsonc` drops a comma before a closing bracket inside a string too, because the second step looks at the whole text. Rust does the same.
- `serde_json` refuses nesting deeper than 128 levels. Python accepts about 990. Config files do not nest that deep.
- The English texts of the manager logs (pending changes, delayed save, path search) stay English. Only the lines that tests or guides quote carry the Python text.
