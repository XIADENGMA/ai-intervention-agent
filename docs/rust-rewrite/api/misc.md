# Misc slice: API map

This page maps the small routes of `web_ui.py`, the skills route and the skill catalog to their Rust port. The pages, the static files, the task routes and the notification settings belong to other slices.

- Python: `web_ui.py` (`:247-285` the docs switch and the fallback page, `:588-660` the hooks and the docs registration, `:667-1146` the six routes), `web_ui_config_sync.py`, `web_ui_routes/skills.py`, `skill_catalog.py` and `protocol.py`.
- Rust: `crates/ai-intervention-agent/src/web/routes/{misc,health,capabilities,time,close,language,config_api,skills,apidocs}.rs`, `web/single_task.rs` and the directory `src/skills/`.
- Evidence: the vector sets `misc_routes`, `misc_skill_text` and `misc_skill_scan`, and the scenarios `misc_*`. See the last section.

## Wiring

`web/routes/mod.rs` merges `misc::misc_router()`. That function merges the `routes()` of `apidocs`, `capabilities`, `close`, `config_api`, `language`, `skills` and `time`. `health::routes()` is merged next to it, as before.

`AppState` has two new fields. `state.single_task` is an `Arc<SingleTask>`: the question that the process was started for. `AppState::with_parts` starts it from `WebSettings::seed`. `state.skills` is a `SkillCache`: the catalog that the last scan made. It starts empty.

Each route wraps its handler in `routes::get(handler, Policy::...)` or `limited(post(handler), Policy::...)`. The pipeline of the web core runs around them: the access list, the origin checks, the token wall, the rate limits, the 404 and 405 pages, `HEAD`, `OPTIONS` and the security headers. A handler builds only its own answer.

The close and update-language routes pick the language of a message with `misc::request_lang`. It is `detect_request_lang`: the best `Accept-Language` entry that the page speaks, else `web_ui.language`, else English.

## Routes

| Python | Rust | Limit | Answer |
| --- | --- | --- | --- |
| `GET /api/config` (`get_api_config`) | `config_api.rs` | `300 per minute` | The page settings, in one of four shapes. |
| `POST /api/close` (`close_interface`) | `close.rs` | default | `{"message":...,"status":"success"}`, then the stop after 0.5 s. |
| `GET /api/health` (`health_check`) | `health.rs` | default | `{"status":"ok","version":"1.9.2"}`. |
| `GET /api/capabilities` (`capabilities`) | `capabilities.rs` | default | `{build_id, features, protocol_version, server_version}`. |
| `GET /api/time` (`server_time`) | `time.rs` | default | `{"monotonic_ms":...,"time_ms":...}`. |
| `POST /api/update-language` (`update_language`) | `language.rs` | `30 per minute` | `{"language":...,"status":"success"}`. |
| `GET /api/skills` (`get_skills`) | `skills.rs` | `60 per minute` | `{"skills":[...],"status":"success","truncated":false}`. |
| `GET /apidocs`, `GET /apidocs/` | `apidocs.rs` | default | One fixed HTML page. |

The default limit is `60 per minute` and `10 per second`. A route with its own limit has only that one. All JSON answers go through `errors::json`: sorted keys, compact, ASCII escapes and a final newline, as `jsonify` writes them. `HEAD` and `OPTIONS` work as in Flask. The routes of the table allow nothing else, and the web core answers 405.

### Errors

| Case | Status | Body |
| --- | --- | --- |
| update-language: the body is no JSON object | 400 | `{"error":"invalid_json" or "invalid_body","message":...,"status":"error"}` from `RequiredJsonObject`. The message follows the language of the request. |
| update-language: the value is not `auto`, `en`, `zh-CN` or `zh-TW` | 400 | `{"message":"不支持的语言: <value>","status":"error"}`, with no `error` key. |
| update-language: the config refused the write | 500 | `{"message":<notify.updateFailed>,"status":"error"}` |
| config: the read panicked | 500 | `error_body()`: the empty page with `language` `auto`, `has_content` false and `initial_empty` true. |
| skills: the scan panicked | 500 | `{"message":<feedback.serverError>,"status":"error"}` |
| any route: the wrong method, the limit, the access list, the token wall | 405, 429, 403, 401 | The web core. |

The two 500 answers of config and skills cannot be reached by input. Python reaches them when the config manager raises. The Rust config handle does not raise, so only a panic gets there.

## `GET /api/config`

The handler first calls `config_sync::ensure_task_queue_runtime_hooks`. Then it builds the answer on the blocking pool, because making a task active writes the snapshot file of the queue. `body_for(queue, single, config, clock)` is the pure part. It takes the queue as a `TaskSource`, so that a test can stand in a state that the real queue never reaches.

The answer has one of four shapes. They are tried in this order.

| Shape | When | Keys |
| --- | --- | --- |
| Active task | The queue has an active task. | `prompt`, `prompt_html` (always `""`), `predefined_options` (may be `null`), `predefined_options_defaults`, `task_id`, `auto_resubmit_timeout`, `remaining_time`, `server_time`, `deadline`, `language`, `persistent` (true), `has_content` (true), `initial_empty` (false), `feedback_placeholder`, `header_label`, `loop_id`, `loop_objective`, `loop_phase`, `success_criteria`, `iteration_label`. |
| First waiting task | No task is active and one waits. The route makes it active and answers as above. The queue keeps one task active while any waits, so this branch is a guard. | The same keys. |
| All done | The queue has tasks and all are completed. | `prompt` `""`, `prompt_html` `""`, `predefined_options` `[]`, `predefined_options_defaults` `[]`, `task_id` `null`, `auto_resubmit_timeout` 0, `language`, `persistent` (true), `has_content` false, `initial_empty` false. |
| Single question | The queue is empty. | `prompt`, `prompt_html`, `predefined_options`, `predefined_options_defaults`, `task_id`, `auto_resubmit_timeout`, `remaining_time` (the same number), `language`, `persistent`, `has_content`, `initial_empty` from `state.single_task`. |

Details that Python hides in its code:

- `language` is `web_ui.language` as the file has it. It is not checked against the four values.
- `remaining_time` of a task is `max(0, int(timeout - (now_monotonic - created_at_monotonic)))`, and 0 for a completed task or a timeout of 0 or less.
- `deadline` is `created_at.timestamp() + auto_resubmit_timeout`. The route reads the monotonic clock first and the wall clock second, as Python does.
- In the single question shape the countdown is `validate_auto_resubmit_timeout(frontend_countdown)` while no caller named it: 0 for 0 or less, else held between 10 and 3600. The route stores that number in the state, as Python does.
- No key is hidden from a client that is not on the loopback. Python has no such rule either.

## The single question and the countdown hook

`web/single_task.rs` holds the part of `WebFeedbackUI` that the page needs when the queue is empty.

| Python | Rust |
| --- | --- |
| `current_prompt`, `current_options`, `current_options_defaults`, `current_task_id`, `current_auto_resubmit_timeout`, `_single_task_timeout_explicit`, `has_content`, `initial_empty`, `_state_lock` | `SingleTaskState.{prompt, options, options_defaults, task_id, auto_resubmit_timeout, timeout_explicit, has_content, initial_empty}` behind `SingleTask::lock()`. |
| The part of `WebFeedbackUI.__init__` that sets them | `SingleTaskState::new(prompt, options, task_id, timeout)`, `SingleTaskState::from(&Seed)` and `SingleTask::reset(state)`. |
| `_get_default_auto_resubmit_timeout_from_config` | `config_sync::default_auto_resubmit_timeout(&ConfigHandle)`. For a typed snapshot, `countdown::default_auto_resubmit_timeout(&Config)`. |
| `_ensure_task_queue_runtime_hooks_registered`, `_task_queue_runtime_hooks_registered` and its lock | `config_sync::ensure_task_queue_runtime_hooks(&AppState)`, with a `Once` in `AppState::hooks`. |
| `_ensure_feedback_timeout_hot_reload_callback_registered`, `_FEEDBACK_TIMEOUT_CALLBACK_REGISTERED` and its lock | The same function. |
| `_sync_existing_tasks_timeout_from_config` | `config_sync::TimeoutSync::apply`. It is the body of the callback. |
| `_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT` | `TimeoutSync::last_applied`. |
| `_CURRENT_WEB_UI_INSTANCE` | Dropped. The callback holds the `Arc<SingleTask>` itself. |

The service-web slice owns `config_sync.rs`. This page keeps the rows because the route calls it.

What other slices must do:

- **service-web** starts the state from the command line: `AppState::with_parts` builds `single_task` from `WebSettings::seed`, which `run::Plan::from_args` fills. `cli::WebArgs` lets a later flag replace an earlier one, as `argparse` does. The scenario `misc_config_single_question` shows both.
- **tasks-write** writes the fields through `state.single_task.lock()` where Python writes `self.current_*`. `POST /api/update` sets the prompt, the options, the task id, the countdown, `timeout_explicit` (true when the body names a countdown) and `has_content`, and it empties `options_defaults`. `POST /api/submit` empties the prompt and the options and clears `has_content`. `update_content` does what `/api/update` does without the countdown. None of them touches `initial_empty`.
- **notify-settings** changes `feedback.frontend_countdown` through the config handle. The hook sees the change and runs inside it, as Python's callback does. With a manager the callback hangs on the manager. With a handle that has none it hangs on the handle (`register_local_change_callback`).

The hook starts with the first handled `GET /api/config`. It records the default of that moment as its baseline and changes no task. A later change goes to every task that has no countdown of its own, to the single question while `timeout_explicit` is false, and nowhere else. A change that gives the same number as the last one does nothing. The scenarios `misc_config_hot_reload` and `misc_config_hot_reload_late` record this.

## Names of `web_ui.py` and `protocol.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `GITHUB_URL` | The link inside `routes/apidocs.html`. | The page was made with `_SWAGGER_DISABLED_FALLBACK_HTML.format(github_url=GITHUB_URL)` on the oracle. |
| `get_project_version` | `CARGO_PKG_VERSION`, as `health::VERSION`. | A binary has no package metadata. The `"unknown"` branches are dropped. |
| `_SWAGGER_ENABLED_TRUTHY_VALUES`, `_is_swagger_enabled_via_env` | `apidocs::swagger_enabled(raw)` and `apidocs::SWITCH_ENV` | `strip().lower()` in `1`, `true`, `yes`, `on`. |
| `_SWAGGER_DISABLED_FALLBACK_HTML` | `routes/apidocs.html` and `apidocs::page()` | |
| `_register_swagger_disabled_fallback` | `apidocs::routes()` | Both paths answer the same page. |
| `_init_swagger_lazy` | Dropped. See the decision `swagger-live-open`. | |
| `_MISSING_OPTION_DEFAULTS` | Dropped. | `options_defaults` always exists in `SingleTaskState`. |
| `_task_predefined_options_defaults` | `unwrap_or_default` in `config_api::task_body` | |
| `_task_remaining_time` | `Task::get_remaining_time(now_monotonic)` | |
| `shutdown_server` | `AppState::shutdown_server` of the web core | `close.rs` calls it after 500 ms. |
| `persistence_note` of `_config_persistence.py` | Inline in `language.rs`. | `persisted: false` when `config.on_disk_config_invalid()` is true. |
| `require_json_object` | `RequiredJsonObject` of the web core | |
| `PROTOCOL_VERSION` | `capabilities::PROTOCOL_VERSION` | `"1.0.0"` |
| `get_capabilities(server_version, build_id, extra_features)` | `capabilities::get_capabilities(server_version, build_id, extra_features)` | Five features, all true. An extra feature replaces a base one. An empty version is `"unknown"`. |
| `get_server_clock` | `time::server_clock(unix_seconds, monotonic_seconds)` | `int(x * 1000)`, which cuts toward zero. |
| `__all__` of `protocol.py` | None. | |
| The `AIIA_BUILD_ID` read | `capabilities::BUILD_ID_ENV`, read on each request. | No strip. |
| The `AI_AGENT_ENABLE_SWAGGER` read | Once, when `apidocs::routes()` runs. | The fallback page says that the variable is read once at the start. |

## Names of `web_ui_routes/skills.py` and `skill_catalog.py`

| Python | Rust |
| --- | --- |
| `SkillRoutesMixin._setup_skill_routes`, `get_skills` | `routes/skills.rs`, `routes()` |
| `get_config` of `skills.py` | Dropped. The route reads `state.config.snapshot()`. |
| `DEFAULT_SKILL_DIRS`, `normalize_skill_dirs` | `skills::{DEFAULT_SKILL_DIRS, normalize_skill_dirs}`, re-exported from `config::dirs`. |
| `SKILL_FILE_NAME`, `COMMAND_DIR_NAMES`, `MAX_ENTRIES`, `MAX_SCAN_DEPTH`, `MAX_DIR_ENTRIES`, `MAX_FRONTMATTER_BYTES`, `MAX_NAME_LENGTH`, `MAX_DESCRIPTION_LENGTH`, `SCAN_BUDGET_SECONDS`, `CACHE_TTL_SECONDS` | The same names in `skills/mod.rs`. |
| `_SKIPPED_DIR_NAMES` | `SKIPPED_DIR_NAMES` in `skills/scan.rs`. |
| `_AUTO_LOCATIONS` | `AUTO_LOCATIONS` in `skills/roots.rs`. |
| `_KEY_RE`, `_NESTED_START_RE`, `_COMMENT_RE`, `_SIMPLE_ESCAPES`, `_HEX_ESCAPE_LENGTHS`, `parse_frontmatter`, `_parse_mapping`, `_parse_scalar`, `_strip_comment`, `_parse_quoted`, `_parse_escape` | `skills/frontmatter.rs`: `parse_frontmatter` and private functions. The regexes are hand-written scanners. |
| `_WHITESPACE_RE`, `_TOKEN_SEPARATOR_RE`, `_CONTROL_RE`, `_SLASH_SAFE_RE`, `_TRIGGER_NAME_RE` | `is_control`, `is_slash_safe`, `is_trigger_start`, `is_trigger_continue`, `ignorecase_is` and the private `trigger_token` in `skills/entry.rs`. |
| `_clip`, `_clean_token`, `slash_token`, `_is_false`, `_first_body_line`, `build_entry` | `clip`, the private `clean_token`, `slash_token`, `is_false`, `first_body_line`, `build_entry` in `skills/entry.rs`. |
| `SkillEntry` (TypedDict) | `SkillEntry` with `to_json()`. Keys: `description`, `insert`, `kind`, `name`, `source`. |
| `Catalog` (TypedDict) | `Catalog` with `to_json()`. Keys: `skills`, `truncated`. |
| `SkillRoot`, `resolve_skill_roots`, `_describe`, `_role_of`, `_identity` | `SkillRoot`, `resolve_skill_roots`, and the private `describe`, `role_of`, `identity_of` in `skills/roots.rs`. |
| `_read_head`, `_list_dir`, `_is_dir`, `_is_file`, `_walk_skill_files`, `_scan_skill_root`, `_scan_command_root`, `scan_roots` | `decode_head`, `scan_roots` and private functions in `skills/scan.rs`. |
| `_cache_lock`, `_cache_key`, `_cache_value`, `_cache_stamp`, `get_catalog`, `invalidate_cache` | `SkillCache` in `skills/cache.rs` with `get_catalog` and `invalidate`. The cache lives in `AppState`, not in module globals. |
| `logger` (both modules) | `tracing`. The warning of `get_catalog` goes with the dropped scan-error branch. The error of the route is `tracing::error!` in `routes/skills.rs`. |

The route adds `status: "success"` to `Catalog::to_json()`.

The walk reads the clock where Python reads it: once per directory for skills and once per name for commands. A test with a fake clock sees the same cut-off. A catalog holds at most 1000 rows. The rows are sorted by the case-folded token, then by kind. The first directory that defines a token keeps it.

## Decisions and quirks

Each line has a row in `docs/rust-rewrite/decisions/misc.tsv` under the label in brackets.

- `[swagger-live-open]` The live Swagger UI is not built. With `AI_AGENT_ENABLE_SWAGGER` on, `/apidocs` and `/apidocs/` answer the fallback page, which tells the reader to set a variable that is already set. The oracle serves Swagger in that case, so no scenario records it. The lead asks the user whether the live docs are wanted.
- `[config-hook-methods]` Python registers the countdown hook for any request whose path is `/api/config`, also a refused `POST`. Rust registers it on the first handled `GET`. A change that comes between a refused `POST /api/config` and the first `GET` is applied by Python and not by Rust.
- `[time-monotonic-base]` `monotonic_ms` counts from the start of the process. Python reports `time.monotonic()`, which counts from an arbitrary point such as the boot. A client uses only differences of that clock.
- `[naive-created-at]` A `created_at` without an offset is read as UTC for `deadline`. Python reads it as local time. Tasks that the queue makes carry an offset, so only an old snapshot is affected.
- `[build-id-lossy]` A value of `AIIA_BUILD_ID` that is no UTF-8 shows with U+FFFD. Python would show surrogate escapes.
- `[invalid-utf8-names]` A file or directory name that is no UTF-8 is read lossily by the skills scan. Python reads it with surrogate escapes. It is the same kind of divergence as `D1`.
- `[single-task-state]` The single question is a struct in `AppState`, not fields of a Flask object. The route reads it, and service-web and tasks-write write it. The contract is in the section above.
- `[hot-reload-path]` The countdown hook runs inside the config change when the handle has a manager, as in Python. Without a manager it runs on a task that follows the change feed. The second path exists for tests and for the stand-in loader.
- `[config-500-branch]` The 500 answer of `/api/config` and of `/api/skills` is reached only by a panic.
- `[skills-scan-error]` Python turns an error of the scan into an empty catalog. A Rust scan cannot raise, so that branch is dropped. A directory that cannot be read gives no rows, as in Python.
- `[skills-cache-in-state]` The 30 s cache is a field of `AppState`. A test builds its own state, so no test needs `invalidate_cache`.
- `[persisted-false-unrecorded]` The `persisted: false` answer of update-language needs a config file that does not parse. A scenario cannot break the file, so only the integration test in `tests/misc_routes.rs` covers it. It needs `ConfigHandle::open`, which service-web brings.

## Evidence

Vector sets, each replayed by a test in `crates/ai-intervention-agent/tests/`:

| Set | Recorder | What it holds |
| --- | --- | --- |
| `misc_skill_text` | `tools/golden/vectors/misc_skill_text.py` | Front matter (3026 texts), entries (1826), tokens (3072), clips (600), head decoding (2300), and the character classes (5 classes over every code point, 11 letters). |
| `misc_skill_scan` | `tools/golden/vectors/misc_skill_scan.py` | Catalogs of 10 generated trees: odd names, links, depth, limits, the clock. |
| `misc_routes` | `tools/golden/vectors/misc_routes.py` | The shapes of `/api/config` through the real function with a fake queue and a frozen clock (541 states), the capabilities (38), the clock truncation (609), the docs switch (604 values) and the text of the docs page (1227 characters). |

The recorders run twice to the same bytes. `misc_skill_scan.json` is kept as plain JSON, since it is 105 KB.

Scenarios, recorded on the oracle and verified on the Rust binary with `cargo xtask contract verify misc`:

| Route | Scenarios |
| --- | --- |
| `/api/health` | `misc_health` |
| `/api/capabilities` | `misc_capabilities`, `misc_capabilities_build_id`, `misc_capabilities_build_id_padded` |
| `/api/time` | `misc_time` |
| `/apidocs`, `/apidocs/` | `misc_apidocs`, `misc_apidocs_switch_off` |
| `/api/close` | `misc_close_default`, `misc_close_zh_cn`, `misc_close_zh_tw`, `misc_close_configured_language`, `misc_close_header_beats_config`, `misc_close_unusable_header`, `misc_close_quality_values` |
| `/api/update-language` | `misc_update_language`, `misc_update_language_values`, `misc_update_language_types`, `misc_update_language_bodies`, `misc_update_language_rate_limit` |
| `/api/skills` | `misc_skills_catalog`, `misc_skills_order`, `misc_skills_none`, `misc_skills_forms`, `misc_skills_rate_limit` |
| `/api/config` | `misc_config_default`, `misc_config_language_{en,zh_cn,zh_tw,unlisted}`, `misc_config_countdown_{off,negative,low,mid,high}` |

No scenario of this slice is in `contract/pending.txt`. `misc_config_single_question` passes since service-web starts the single task from the flags of the command line. `misc_config_tasks`, `misc_config_task_countdown`, `misc_config_hot_reload` and `misc_config_hot_reload_late` pass since tasks-write and notify-settings are merged.

The skills scenarios read the trees under `contract/fixtures/misc_skills/`. The harness runs each server in the root of the repository, so the setting names the trees with relative paths. The default setting `auto` is not recorded. It reads `.cursor/skills` and its siblings under the root, which a developer machine may have. The vectors cover `auto` on generated trees.

The harness did not always set that directory. It used the directory of its caller. That was the root under `cargo xtask` and the crate directory under `cargo test`, and the catalog scenarios found no skills in the second case. `crates/aiia-contract/src/server.rs` now sets the directory (commit `e256ac06`). It is the one edit outside the slice.

### In-process tests

`crates/ai-intervention-agent/tests/misc_routes.rs` holds 32 tests. They drive the router with a real `AppState`, a fake clock and a temporary config file. They reach what a scenario cannot:

- the half second between the answer of `/api/close` and the stop, on a paused clock;
- the limit of 10 requests a second on the six routes that have no limit of their own;
- the countdown callback: one registration, a baseline at the first page request, and no change for another setting;
- the write of a saved language into a file that has comments;
- the `persisted: false` answer on a file that does not parse.

### Mutation check

A script outside the repository broke 110 rules of the slice, one change at a time, and ran the tests of the group after each change. It put every line back. 107 changes made a test fail. The groups are front matter (12 changes), entries and tokens (18), roots (8), scan (17), cache (5), config route (13), single task and hot reload (7), language (6) and the small routes (24).

The first run showed holes in the vectors and in the route tests. They are closed in commits `d305d809` and `bef21002`. Three changes still pass every test:

- `S12`: the front matter parser does not skip a comment line. `match_key` refuses such a line anyway.
- `Q02`: the word `auto` expands again at its second place. The identity check drops the same roots.
- `C14`: the scan keeps the entries that it read before a failing listing. A real disk does not fail in the middle of a listing, so no recorded test can show it.

One rule has a unit test and a pending scenario, and no recorded vector: a countdown that a caller named survives a change of the setting (`T05`).
