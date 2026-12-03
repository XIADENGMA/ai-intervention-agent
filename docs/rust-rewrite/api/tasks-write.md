# Tasks-write slice: API map

This page maps the Python routes that change tasks and take answers to their Rust port. It lists every function, class and constant of the slice, with its Rust counterpart or the reason it was dropped.

- Python: the six write views of `web_ui_routes/task.py`, all of `web_ui_routes/feedback.py`, `WebFeedbackUI.update_content` in `web_ui.py`, `_get_default_auto_resubmit_timeout_from_config` in `web_ui_config_sync.py`, and the route half of `web_ui_routes/_task_answer.py`.
- Rust: `crates/ai-intervention-agent/src/web/routes/tasks/{create,extend,freeze,activate,close,submit}.rs`, `web/routes/feedback/{submit,update,get}.rs`, and four shared modules: `web/answers.rs`, `web/countdown.rs`, `web/single_task.rs` and `web/routes/json_body.rs`.
- Out of scope: the read routes (`tasks-read`), the SSE bus, the notify routes, the upload reader and validator (`uploads`), and the queue itself (`tasks`). This slice calls them.

## Wiring

`web/routes/tasks/mod.rs` keeps the module list and one function, `write_router()`. Its `router()` merges the write routes after the five read routes. axum merges the method routers of one path text, so `POST /api/tasks` sits next to `GET /api/tasks`.

`web/routes/feedback/mod.rs` has a `router()` of three `.route(...)` lines, one for each view. `web/routes/mod.rs` merges it.

A route module exports `PATH` and `route()`. A route with a `<task_id>` segment builds its method router with `limited_if(post(handler), Policy::Per("..."), has_rule)`. `has_rule` is false for the empty segment, as in `/api/tasks//extend`. Flask has no rule for that path, so the limiter never counts the request and the web core answers 404. A route without a segment uses `limited(post(handler), policy)`.

A handler takes `State<AppState>`. The fields it uses are `tasks` (the queue), `clock`, `config`, and `single_task`, the page state of `web/single_task.rs`. The pipeline of the web core runs around every route: the access list, the origin checks, the token wall, the rate limits, the 404 and 405 pages, `HEAD` and the security headers. A handler only builds its own answer.

## What changes for a caller

1. The queue calls run on the blocking pool with `tokio::task::spawn_blocking`. They take the write lock of the queue and write its snapshot file. A call that panics gives the 500 answer of the route.
2. The fields of `WebFeedbackUI` that the single-task page uses live in `SingleTask`, one struct behind one mutex. It plays the part of `_state_lock`. A caller that needs several fields of one moment holds `SingleTask::lock()`.
3. No route calls the notifier or the SSE bus. The brief expects a new-task notification and a retract on answer. The Python views do not send them. The queue emits the status events, and the SSE bus sends them. The MCP server retracts the push, and `POST /api/notify-new-tasks` notifies. The decision is in `decisions/tasks-write.tsv`.
4. The extend route reads the monotonic clock through `state.clock`, so a test can move time.
5. The 500 of `POST /api/submit` is the generic page of the web core. That view has no `try` in Python. The task routes answer `{"success": false, "error": "服务器内部错误"}` where Python has a `try`.
6. A body that Python reads with `request.get_json` goes through `routes/json_body.rs`. The shared extractors of `web::body` word their errors for the routes that use `require_json_object`. Create and update word theirs on their own.
7. A task answer is logged with its counts and no user agent or referer.

## Routes

| Python | Rust | Limit | Body | Answer |
| --- | --- | --- | --- | --- |
| `POST /api/tasks` (`create_task`) | `create.rs`, `PATH = "/api/tasks"` | `60 per minute` | JSON object | `{success, task_id}`, plus `placeholder_truncated`, `placeholder_original_length` and `placeholder_max_length` when the placeholder was cut |
| `POST /api/tasks/<task_id>/extend` (`extend_task_deadline`) | `extend.rs`, `PATH = "/api/tasks/{task_id}/extend"` | `10 per minute` | optional JSON object | `{success, extends_used, extends_max, new_remaining_time, new_auto_resubmit_timeout}` |
| `POST /api/tasks/<task_id>/freeze` (`freeze_task_deadline`) | `freeze.rs` | `10 per minute` | none | `{success, new_auto_resubmit_timeout}` |
| `POST /api/tasks/<task_id>/activate` (`activate_task`) | `activate.rs` | `60 per minute` | none | `{success, active_task_id}` |
| `POST /api/tasks/<task_id>/close` (`close_task`) | `close.rs` | `30 per minute` | none | `{success}`, or `{success, skipped, reason}` for an answered task |
| `POST /api/tasks/<task_id>/submit` (`submit_task_feedback`) | `submit.rs` | `60 per minute` | form | `{success, message}` |
| `POST /api/submit` (`submit_feedback`) | `feedback/submit.rs`, `PATH = "/api/submit"` | `60 per minute` | form or JSON object | `{status, message, persistent, clear_content}` |
| `POST /api/update` (`update_content`) | `feedback/update.rs`, `PATH = "/api/update"` | default | JSON object | the new page state |
| `GET /api/feedback` (`get_feedback`) | `feedback/get.rs`, `PATH = "/api/feedback"` | default | none | `{status, feedback}` |

The default limits are 60 per minute and 10 per second. They are counted for each route, as `@self.limiter.limit(...)` does for each Flask view. A request that fails inside a route counts. A request with a method that the route does not have is a 405 and does not count. The 429 body is `{"error":"rate_limit_exceeded"}` with `Retry-After` and the `X-RateLimit-*` headers.

`HEAD /api/feedback` works as in Flask, and it takes the answer like a `GET`.

### Errors of the task routes

Every body below has the `\uXXXX` escapes, the sorted keys and the final newline of `jsonify`, through `errors::json`. A body that the table shows with `C`, `N`, `T` or `M` has the code, the count, the countdown or the catalog text in that place.

| Route | Case | Status | Body |
| --- | --- | --- | --- |
| create | the body is not JSON, or has no JSON content type | 400 | `{"error":"请求体必须是合法的 JSON，并带上 Content-Type: application/json","success":false}` |
| create | the JSON is not an object | 400 | `{"error":"请求体必须是 JSON 对象，不能是数组或单个值","success":false}` |
| create | the body is over the limit of the app | 413 | the web core envelope |
| create | `task_id` (or `id`) is missing, not a string or blank | 400 | `{"error":"缺少必要参数：task_id（或 id）","success":false}` |
| create | `prompt` (or `message`) is missing, not a string or empty | 400 | `{"error":"缺少必要参数：prompt（或 message）","success":false}` |
| create | the id is `.` or `..`, has a `/`, has a control character, or is over 512 characters | 400 | `{"error":"task_id 不能是 . 或 ..","success":false}`, `task_id 不能含 /`, `task_id 不能含控制字符`, `task_id 最长 512 个字符` |
| create | `predefined_options` is not an array | 400 | `predefined_options（或 options）必须是数组` |
| create | an option is not a string | 400 | `predefined_options（或 options）元素必须是字符串` |
| create | `predefined_options_defaults` is not an array | 400 | `predefined_options_defaults 必须是布尔数组` |
| create | the countdown is `null`, a boolean, or no integer | 400 | `auto_resubmit_timeout（或 timeout）必须是整数` |
| create | the queue is full, the id exists, or the prompt is too large | 409 | `{"error":"任务队列已满或任务ID重复","success":false}` |
| extend | `seconds` is not an integer | 400 | `{"code":"invalid_seconds","error":"seconds 必须是整数","success":false}` |
| extend | `reason` is not `manual` or `typing` | 400 | `{"code":"invalid_reason","error":"reason 必须是 manual 或 typing","success":false}` |
| extend, freeze, close, task submit | no such task | 404 | `{"error":"任务不存在","success":false}` |
| extend | the task is answered, has no countdown, or `seconds` is outside 10 to 300 | 400 | `{"code":C,"error":C,"extends_max":3,"extends_used":N,"success":false}` with `C` one of `task_completed`, `auto_resubmit_disabled`, `invalid_seconds` |
| extend | the allowance is used up (3 manual, 30 typing) | 422 | the same body with `C = extends_limit_reached` |
| freeze | the task is answered | 400 | `{"code":"task_completed","error":"task_completed","new_auto_resubmit_timeout":T,"success":false}` |
| freeze | the countdown is off already (also a timeout of 0) | 409 | the same body with `already_frozen` |
| activate | no such task, or an answered task | 400 | `{"error":"切换任务失败","success":false}` |
| close | the task is answered | 200 | `{"reason":"task_completed","skipped":true,"success":true}` |
| task submit | the body holds no answer | 400 | `{"error":"invalid_body","message":M,"status":"error","success":false}` |
| task submit | `selected_options` is not a JSON array string, not an array, or has a non-string element | 400 | `selected_options 必须是 JSON 数组字符串`, `selected_options 必须是 JSON 数组`, `selected_options 数组元素必须是字符串` |
| task submit | the task is answered already | 409 | `{"error":"task_already_answered","message":M,"status":"error","success":false}` |
| task submit | the task is gone when the queue refuses | 404 | `{"error":"任务不存在","success":false}` |
| task submit | a body over the limit | 413 | the web core envelope |
| task submit | a multipart part without a name | 500 | `{"error":"服务器内部错误","success":false}` |

`M` is a text of the catalog in the language of the request, from `Accept-Language`, then the setting of the page, then English. The error texts of create, extend, freeze, activate, close and the check of `selected_options` are fixed Chinese, as in Python.

### Errors of the feedback routes

| Route | Case | Status | Body |
| --- | --- | --- | --- |
| submit | the JSON is not valid or the type is not JSON | 400 | `{"error":"invalid_json","message":M,"status":"error"}` |
| submit | the JSON is not an object | 400 | `{"error":"invalid_body","message":M,"status":"error"}` |
| submit | `task_id`, `feedback_text` or `user_input` is not text and not `null` | 400 | `{"error":"invalid_value","fields":[...],"message":M,"status":"error"}` |
| submit | a form holds fields or files but no answer | 400 | `{"error":"invalid_body","message":M,"status":"error","success":false}` |
| submit | `task_id` names no task | 404 | `{"error":"任务不存在","success":false}` |
| submit | the task is answered already | 409 | `task_already_answered`, as in the task route |
| submit | a body over the limit | 413 | the web core envelope |
| submit | a multipart part without a name | 500 | the generic page of the web core |
| update | the JSON is unreadable | 400 | `{"error":"invalid_json","message":M,"status":"error"}` |
| update | the JSON is not an object | 400 | `{"error":"invalid_body","message":M,"status":"error"}` |
| update | `prompt` is missing | 400 | `{"error":"missing_field","message":M,"status":"error"}` |
| update | `prompt` or `predefined_options` has the wrong type | 400 | `{"error":"invalid_field_type","message":M,"status":"error"}` |
| update | `auto_resubmit_timeout` is no integer | 400 | `{"error":"invalid_field_value","message":M,"status":"error"}` |
| update | a body over the limit | 413 | the web core envelope |
| get | an answer is waiting | 200 | `{"feedback":{...},"status":"success"}` |
| get | no answer | 200 | `{"feedback":null,"status":"waiting"}` |

## Python symbols

### `web_ui_routes/task.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `create_task` | `create::create_task` (the handler), `create::accept` (the checks), `create::create` (checks and queue call) | The four older keys are read through `newer_or_older`. |
| `extend_task_deadline` | `extend::extend_task_deadline` | The body is checked before the task is looked up. |
| `freeze_task_deadline` | `freeze::freeze_task_deadline` | |
| `activate_task` | `activate::activate_task` | |
| `close_task` | `close::close_task` | The queue is read first and written second. |
| `submit_task_feedback` | `submit::submit_task_feedback` (the handler), `submit::store` (the images and the queue call) | The task is looked up before the body is read. |
| `TaskRoutesMixin._setup_task_routes`, the six write views | `tasks::write_router` | The read views are `tasks::router`. |
| `@self.limiter.limit("...")` on each view | `Policy::Per("...")` in each `route()` | |
| `COUNTDOWN_EXTENDS_MAX`, `COUNTDOWN_EXTEND_DEFAULT_SECONDS`, `COUNTDOWN_EXTEND_SECONDS_MIN`, `COUNTDOWN_EXTEND_SECONDS_MAX`, `COUNTDOWN_EXTEND_REASON_MANUAL`, `COUNTDOWN_EXTEND_REASON_TYPING`, `COUNTDOWN_EXTEND_REASONS`, `COUNTDOWN_TYPING_EXTENDS_MAX`, `TASK_ID_MAX_LENGTH` | `web::task_view`, the same names | Defined by `tasks-read`. This slice imports them. |
| `_task_id_unusable_reason` | `task_view::task_id_unusable_reason` | Defined by `tasks-read`. |
| `_parse_bool_query` | `task_view::parse_bool_query` | `submit_task_feedback` reads `auto_resubmit` with it. |
| `_get_default_auto_resubmit_timeout_from_config` (in `web_ui_config_sync.py`) | `countdown::default_auto_resubmit_timeout(&Config)` | The config loader folds the old key `auto_resubmit_timeout` into `frontend_countdown`, so one field is enough. |
| `int(value)` on a JSON value, in create and update | `countdown::int_from_value(&Value) -> Option<i64>` | `None` is the `TypeError` or `ValueError`. A number beyond 64 bits saturates, because both callers clamp. |
| `validate_auto_resubmit_timeout` | `config::network::validate_auto_resubmit_timeout` | Ported by the config slice. |
| `parse_prompt_images` | `web::uploads::prompt_images::parse_prompt_images` | Ported by `uploads`. Create calls it after the checks. |
| `clean_predefined_options`, `normalize_option_default` | `mcp::options::{clean_predefined_options, normalize_option_default}` | Ported by `mcp`. |
| `PLACEHOLDER_MAX_LENGTH` | `constants::PLACEHOLDER_MAX_LENGTH` | 200. |
| `get_task_queue()`, `task_queue.add_task`, `extend_task_deadline`, `freeze_task_deadline`, `set_active_task`, `remove_task`, `complete_task` | `state.tasks`, `TaskQueue::{add_task, extend_task_deadline, freeze_task_deadline, set_active_task, remove_task, complete_task}` | The queue API is `api/tasks.md`. |
| `_SSE_*` constants, `_SSEBus`, `_on_task_status_change`, `_ensure_sse_callback_registered`, `SSELatencySnapshot`, `SSEBusStatsSnapshot`, the `_format_sse_*` functions | not in this slice | The SSE slice owns them. |
| `_parse_since_iso`, `_task_modified_since`, `_strip_images_from_result`, the markdown helpers | not in this slice | `tasks-read` owns them. |

### `web_ui_routes/feedback.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | Dropped as a symbol. Logs name lengths and counts, never values, as Python does. |
| `_sanitize_selected_options` | `answers::sanitize_selected_options(&Value) -> Vec<String>` | At most 50 items, each stripped, none empty, none over `MAX_STORED_OPTION_LENGTH`, no repeat. |
| `_selected_options_from_form` | `answers::selected_options_from_form(&str) -> Vec<String>` | A value that is no JSON means no selection. |
| `FeedbackRoutesMixin`, `_setup_feedback_routes` | `feedback::router` | |
| `submit_feedback` | `feedback::submit::submit_feedback` with `from_form`, `from_json`, `holds_an_answer`, `finish` | `finish` runs on the blocking pool. |
| `update_content` (the view) | `feedback::update::update_content` with `clean_options` and `task_id_of` | |
| `get_feedback` | `feedback::get::get_feedback` | |
| the `500` of a failed view | `errors::internal_server_error` | There is no `try` in Python. |
| `MAX_MESSAGE_LENGTH` (1,000,000), the 500 character cut of an option | `mcp::options::MAX_MESSAGE_LENGTH`, `update::OPTION_MAX_CHARS` | Both cuts end in `...`. |

### `web_ui.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `WebFeedbackUI.update_content` | `SingleTask::update_content(&str, Option<Vec<String>>, Option<String>)` | Replaces the prompt, the options and the task id, and clears the defaults. It keeps the countdown and the answer. `has_content` follows the prompt without stripping it. |
| the fields `current_prompt`, `current_options`, `current_options_defaults`, `current_task_id`, `current_auto_resubmit_timeout`, `_single_task_timeout_explicit`, `has_content`, `initial_empty`, `feedback_result` | `single_task::SingleTaskState`, with `SingleTaskState::new` for `__init__`, `From<&Seed>` for the command line and `Default` for a page with no prompt | |
| `_state_lock` | `SingleTask::lock()` | The mutex ignores poison, because the fields stay valid. |
| `self.feedback_result = ...` at the end of `/api/submit` | `SingleTask::record_answer` | Keeps the answer, empties the prompt and the options. Leaves the option defaults. |
| the read and clear of `/api/feedback` | `SingleTask::take_feedback` | An empty answer counts as none, and is cleared. |
| every other member of `WebFeedbackUI` | not in this slice | Routes of other slices, the server loop and the page assets. |

### `web_ui_routes/_task_answer.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `ANSWER_FIELDS`, `request_holds_an_answer` | `tasks::answer::{ANSWER_FIELDS, request_holds_an_answer}` and `ParsedForm::holds_an_answer` | Ported by `tasks`, with the form reader of `uploads`. |
| `refused_answer_response` | `tasks::answer::{refused_answer, AnswerRefusal}` for the cause, `answers::refused_answer_response` for the response | The response adds the catalog text in the language of the request. |
| `no_answer_response` | `tasks::answer::no_answer_body` for the body, `answers::no_answer_response` for the response and the log | The log names the content type and the file fields, never a value. |
| the helpers that read the language and a catalog text | `answers::{request_lang, request_text}` | |

### `prompt_switching.py`

Dropped from this slice. The brief names it, but no view of the slice imports it. The config slice ports it (`config/prompt_switching.rs`) for the settings routes.

## Shared Rust modules

| Module | What it holds | Why it exists |
| --- | --- | --- |
| `web/answers.rs` | `sanitize_selected_options`, `selected_options_from_form`, `request_lang`, `request_text`, `refused_answer_response`, `no_answer_response` | Both submit routes use them. Neither route module may import the other. |
| `web/countdown.rs` | `int_from_value`, `default_auto_resubmit_timeout` | Create and update read the countdown the same way. |
| `web/single_task.rs` | `SingleTaskState`, `SingleTask`, `Seed`, `FeedbackResult`, `empty_result` | The page state is shared by the three feedback routes. `AppState::with_parts` builds it from the command line, and the misc routes read it. |
| `web/routes/json_body.rs` | `get_json`, `GetJsonError`, `payload_too_large` | `request.get_json(silent=False)` for create and update, which word their errors themselves. |

## Behavior worth knowing

These are Python behaviors that the port keeps. Some look wrong. Each one is recorded in a vector or a scenario.

### Create and update

- A newer key that holds `null` hides its older name. `{"task_id": null, "id": "x"}` has no task id. The older key counts only when the newer key is absent.
- Create rejects a boolean countdown and `null`. Update runs `int()` on it, so `true` becomes 1 and is clamped up to 10. A float is cut toward zero by `int()` in both routes.
- Python reads `prompt_images` before it checks the id and the prompt. The parse cannot fail and has no visible effect, so Rust parses last and skips the work for a refused request.
- A placeholder is reported as cut when it is over 200 characters after stripping. The queue cuts it. A placeholder of exactly 200 characters is kept.
- A 409 from create has one text for three causes: the queue is full, the id exists, the prompt is too large.
- Create and update refuse a body that has another content type with a 400, and they do not read it. A declared length over the limit gives no 413 for such a body.
- Update drops the options that are not strings, strips the others, drops the blank ones, cuts an option over 500 characters, and keeps repeats. A prompt over 1,000,000 characters is cut and ends in `...`.
- Update resets the option defaults and drops a waiting answer. `has_content` is true when the stripped prompt is not empty.
- A task id that is not a string is read as its Python `str()` by update. A blank one is `null`.

### Extend, freeze, activate, close

- Extend checks `seconds` and `reason` before it looks up the task. An unknown task with a bad `seconds` gets the 400.
- A float `seconds` is refused, though create and update cut floats.
- Freeze of a task whose countdown is 0 gives 409 `already_frozen`.
- Activate of the active task is a success. Activate of an answered task is a 400.
- Close keeps an answered task and says `skipped`. The agent may still fetch the answer.
- `//api/tasks/x/close` is routed in Flask and in Rust. A path with an empty `<task_id>` has no route.

### Submit routes

- `POST /api/submit` without a `task_id` answers the active task. When none is left it only fills the page state.
- The queue and the page state hold the same answer, with the same random file names.
- `/api/submit` stores `images` of a JSON body as they came. It does not check them. The form path checks, encodes and names them (`safe_filename`, `file_hash`, `validated_type`, `validation_warnings`).
- `/api/submit` does not reset the option defaults of the page.
- `/api/submit` strips `feedback_text`. The task route does not.
- A `feedback_text` of only white space is an answer. A file field alone is an answer, even when every file is dropped.
- A form with no field and no file is read as JSON, so it gets `invalid_json`.
- A file name with a path part is dropped. A part without a name gives a 500.
- The task route marks an answer `auto_resubmit: true` only when the form says `auto_resubmit=1`, the text is not blank, and there are no options and no images. `/api/submit` has no such mark.
- `GET /api/feedback` reads and clears. It answers `waiting` when the answer is an empty dict. `HEAD` takes the answer too.

### Decision D1

`NaN`, `Infinity`, a number that overflows a float (`1e400`) and an integer over 64 bits make a body invalid JSON in Rust. Python reads all of them. The effects in this slice are:

- Extend reads its body with the optional reader, which turns unreadable JSON into an empty object. A body like `{"seconds": 1e400}` or `{"seconds": 99999999999999999999}` extends by the default 60 seconds and answers 200. Python answers 400.
- Create, update and `/api/submit` read their body strictly. Such a number gives 400 `invalid_json`, where Python reads the value.
- A `selected_options` field with such a number inside the array is unreadable in Rust. `/api/submit` selects nothing. The task route answers 400 `selected_options 必须是 JSON 数组字符串`, where Python reads the number and answers 400 `selected_options 数组元素必须是字符串`.
- No vector or scenario holds such a body.

## Tests

| What | Where |
| --- | --- |
| Pure helpers: `int_from_value`, `sanitize_selected_options`, `selected_options_from_form`, `SingleTask::update_content` | `contract/vectors/tasks_write_helpers.json.gz`, recorded by `tools/golden/vectors/tasks_write_helpers.py`, replayed by `tests/vectors_tasks_write_helpers.rs` |
| Every route, in process, on a seeded queue and page | `contract/vectors/tasks_write_routes.json.gz` and `tasks_write_feedback.json.gz`, replayed by `tests/tasks_write_routes.rs` |
| Random bodies for create, update, submit and extend | `contract/vectors/tasks_write_fuzz.json.gz`, same test file |
| Parallel submits take one answer | `tests/tasks_write_race.rs`: one task, one page, both routes, many tasks |
| Over HTTP, against the Flask oracle | `contract/scenarios/tasks_write_*.json`, 23 scenarios |
| The generated files of the scenarios | `Part.generate` in `crates/aiia-contract/src/generate.rs` |

The scenarios are: `create`, `create_images`, `create_fields`, `extend`, `extend_bodies`, `extend_limit`, `extend_seconds`, `freeze`, `activate`, `close`, `task_submit`, `task_submit_images`, `update`, `submit`, `submit_images`, `submit_forms`, `feedback`, `paths`, `body_limits`, `rate_limits`, `rate_limits_default`, `flow` and `json_bodies`.

The rules of the slice were broken one at a time to see the tests fail, and each file was put back. The decision log `decisions/tasks-write.tsv` lists the runs by area.

## Known gaps

These rules are covered by vectors only. A scenario cannot reach them over HTTP.

- Prompts over 1,000,000 characters need a body near the size limit of the app.
- Prompt images of 8 MiB need a base64 body of 11 MiB, which the 500 KB hook for scenario files does not allow.
- The exhaustion of the 30 typing extends needs more requests than the extend limit of 10 a minute allows.
- `GET /api/feedback` on an empty answer dict. No request can store one, because the submit routes refuse an empty answer.
- The page record after an answer. Only `/api/config` shows it, and the misc slice owns that route.

## Notes for the lead

- The server wiring builds `SingleTask` from the command line (`--prompt`, `--predefined-options`, the countdown). `AppState::with_parts` does it with `SingleTaskState::from(&WebSettings::seed)`, and `SingleTaskState::new` takes the same arguments as `WebFeedbackUI.__init__`.
- The misc routes read and write `SingleTask` through `lock()`. They share the one mutex.
