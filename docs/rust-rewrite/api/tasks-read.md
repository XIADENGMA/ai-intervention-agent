# Tasks-read slice: API map

This page maps the Python task read routes to their Rust port. The write routes of the `tasks-write` slice import the shared helpers from it.

- Python: `web_ui_routes/task.py`. The constants and helpers at `:60-150` and `:290-390`, and the five views that read tasks.
- Rust: `crates/ai-intervention-agent/src/web/task_view.rs` and the directory `crates/ai-intervention-agent/src/web/routes/tasks/` (`mod.rs`, `list.rs`, `loops.rs`, `export.rs`, `detail.rs`, `image.rs`).
- Out of scope: the write routes, the SSE bus and the uploads.

## Wiring

`web/routes/mod.rs` declares `mod tasks;` and merges `tasks::router()`. That function is a list of `.route(...)` lines, one for each read route. A submodule exports a `PATH` and a `route()`.

```rust
pub fn router() -> Router<AppState> {
    Router::new()
        .route(list::PATH, list::route())
        .route(loops::PATH, loops::route())
        .route(export::PATH, export::route())
        .route(detail::PATH, detail::route())
        .route(image::PATH, image::route())
}
```

A write route adds a submodule and a `.route(...)` line. axum merges the method routers of one path text, so `POST /api/tasks` sits next to `GET /api/tasks` when it passes the same text `"/api/tasks"`. `PATH` is `pub(super)`, so a sibling module reads it as `super::list::PATH`.

Each `route()` wraps its handler in `routes::get(handler, Policy::Per("..."))`. That call opens a counter scope of its own, as `@self.limiter.limit(...)` does for each Flask view, so two routes never share a count. A write route builds its method router with `limited(post(handler), policy)` from `web::limiter`.

A handler takes `State<AppState>`. `state.tasks` is the `Arc<TaskQueue>` and `state.clock` is the `Arc<dyn Clock>`. The pipeline of the web core runs around every route: the access list, the origin checks, the token wall, the rate limits, the 404 and 405 pages, `HEAD` and the security headers. A handler only builds its own answer.

## What changes for a caller

1. Tasks are snapshots. A read route holds `Arc<Task>` values and never sees a task change under it. Python walks live objects.
2. The two clocks are read once for the whole answer, in `Reading::take`. Every task of the answer then uses the same `server_time` and the same monotonic reading, so `server_time + remaining_time` is one deadline.
3. The sweep is an `async` function. It runs `cleanup_completed_tasks_throttled` on the blocking pool, because that call takes the write lock of the queue.
4. A route answers `500` only where Python has a `try` that Rust can reach. That is the sweep of the list and the detail route. The `try` blocks around the other reads cannot fail in Rust.
5. A bad `<int:index>` and an empty `<task_id>` have no route in Flask. The Rust handler answers the 404 page of the web core for them. See Known gap.

## Routes

| Python | Rust | Limit | Sweeps first | Answer |
| --- | --- | --- | --- | --- |
| `GET /api/tasks` (`get_tasks`) | `list.rs`, `PATH = "/api/tasks"` | `300 per minute` | yes | `{success, tasks, stats, server_time}` |
| `GET /api/loops` (`get_loops`) | `loops.rs`, `PATH = "/api/loops"` | `120 per minute` | no | `{success, loops, server_time}` |
| `GET /api/tasks/export` (`export_tasks`) | `export.rs`, `PATH = "/api/tasks/export"` | `30 per minute` | no | a JSON or Markdown file |
| `GET /api/tasks/<task_id>` (`get_task`) | `detail.rs`, `PATH = "/api/tasks/{task_id}"` | `300 per minute` | yes | `{success, server_time, task}` |
| `GET /api/tasks/<task_id>/images/<int:index>` (`get_task_image`) | `image.rs`, `PATH = "/api/tasks/{task_id}/images/{index}"` | `300 per minute` | no | the image bytes |

`HEAD` works on all five, as in Flask, and counts against the limit. A literal segment wins over a parameter, so `/api/tasks/export` is the export and never a task named `export`.

### Errors

| Case | Status | Body |
| --- | --- | --- |
| detail: no such task | 404 | `{"error":"任务不存在","success":false}` |
| image: no task, no such slot, or an empty slot | 404 | `{"error":"图片不存在","success":false}` |
| export: `format` is not `json` or `markdown` | 400 | `{"error":"unsupported_format","message":"format 必须是 json 或 markdown","success":false}` |
| export: `since` is not a time | 400 | `{"error":"invalid_since","message":"since 必须是 ISO 8601 时间戳（如 2024-01-15T00:00:00Z）","success":false}` |
| list or detail: the sweep panicked | 500 | `{"error":"服务器内部错误","success":false}` from `task_view::internal_error` |
| image: a path with no Flask route | 404 | the web core page, JSON or HTML by `Accept` |
| a method other than GET, HEAD, OPTIONS | 405 | the web core |
| over the limit | 429 | the web core |

The table shows the texts as read. The answer has the `\uXXXX` escapes of `jsonify`. All JSON answers go through `errors::json`: sorted keys, compact, ASCII escapes and a final newline, as `jsonify` writes them. The one exception is the JSON export, which uses `errors::json_text` with `dumps_indent2`.

## `task_view.rs`

The module is `pub`. Each item names the Python helper that it copies.

### Constants

| Python | Rust | Notes |
| --- | --- | --- |
| `COUNTDOWN_EXTENDS_MAX` (3), `COUNTDOWN_EXTEND_DEFAULT_SECONDS` (60), `COUNTDOWN_EXTEND_SECONDS_MIN` (10), `COUNTDOWN_EXTEND_SECONDS_MAX` (300), `COUNTDOWN_TYPING_EXTENDS_MAX` (30) | the same names, `i64` | `i64` is the type of `ExtendLimits` in the queue API. |
| `COUNTDOWN_EXTEND_REASON_MANUAL`, `COUNTDOWN_EXTEND_REASON_TYPING` | the same names, `&str` | `"manual"` and `"typing"`. |
| `COUNTDOWN_EXTEND_REASONS` | `[&str; 2]` | Manual first, then typing. |
| `TASK_ID_MAX_LENGTH` (512) | `usize` | The length counts characters. |

### Task id

| Python | Rust | Notes |
| --- | --- | --- |
| `_task_id_unusable_reason(task_id) -> str \| None` | `task_id_unusable_reason(&str) -> Option<UnusableTaskId>` | `Display` of the variant is the Python text. The checks run in this order: `.` or `..`, a `/`, a control character, more than 512 characters. A control character is below U+0020 or from U+007F to U+009F. |

### Markdown helpers

| Python | Rust | Notes |
| --- | --- | --- |
| `_longest_backtick_run(text) -> int` | `longest_backtick_run(&str) -> usize` | 0 when there is no backtick. |
| `_markdown_fence(text)` | `markdown_fence(&str) -> String` | At least four backticks, and one more than the longest run. |
| `_markdown_code_span(text)` | `markdown_code_span(&str) -> String` | One more backtick than the longest run. A space on both sides when the text starts or ends with a backtick or a space. |
| `_markdown_list_item(marker, text)` | `markdown_list_item(&str, &str) -> String` | `\r\n`, `\r` and `\n` each become one space. |

### Query helpers

| Python | Rust | Notes |
| --- | --- | --- |
| `_parse_bool_query(raw, *, default)` | `parse_bool_query(Option<&str>, bool) -> bool` | Strip, lower case, then `true`, `1`, `yes`, `on` or `false`, `0`, `no`, `off`. Anything else is `default`. Python white space, not ASCII white space, is stripped. |
| `_parse_since_iso(raw) -> (datetime \| None, str \| None)` | `parse_since_iso(Option<&str>) -> Result<Option<PyDateTime>, InvalidSince>` | `Display` of `InvalidSince` is the message of the 400 answer. |
| `_task_modified_since(task, since)` | `task_modified_since(&Task, &PyDateTime) -> bool` | Created or answered at `since` or later. Moments compare as instants. |
| `_strip_images_from_result(result, include_images)` | `strip_images_from_result(Option<&TaskResult>, bool) -> Option<Cow<'_, TaskResult>>` | `Cow::Borrowed` means that the result is unchanged, where Python returns the same object. |

### Serializers

| Python | Rust | Notes |
| --- | --- | --- |
| the dict of one task in `get_tasks` | `list_item(&Task, &Reading) -> Value` | The prompt is cut to 100 characters. It has `extends_used` and `extends_max`, and no `result`. |
| the dict of `task` in `get_task` | `detail_item(&Task, &Reading) -> Value` | The whole prompt, the options and the result. No `extends_used`, `extends_max` or `completed_at`. |
| the dict of one task in `export_tasks` | `ExportedTask::new(&Task, &Reading, include_images: bool)` and `to_value()` | The fields that the JSON file and the Markdown file both read. `to_value` keeps the insertion order of Python. |
| `time.time()` and `time.monotonic()`, read after the tasks | `Reading::take(&dyn Clock)` with `remaining(&Task)` and `deadline(i64)` | `deadline` is `server_time + remaining as f64`. |
| `task_queue.cleanup_completed_tasks_throttled(10, 30.0)` | `sweep_answered(&Arc<TaskQueue>).await -> Result<usize, JoinError>` | `Err` means that the call panicked. |
| `jsonify({"success": False, "error": "服务器内部错误"}), 500` | `internal_error() -> Response` | |

## Behavior worth knowing

These are Python behaviors that the port keeps. Some look wrong. Each one is recorded in a vector or a scenario.

### List, detail and loops

- The list route takes no query parameter. `?status=active&limit=1` changes nothing.
- A list entry holds the first 100 characters of the prompt, counted as code points. The detail and the export keep the whole prompt.
- `deadline` is a float: `server_time` plus the whole seconds that remain.
- The list and the detail route sweep first. They remove answered tasks that are older than 10 s, and they do it at most once in 30 s. The export, the loops and the image route do not sweep, so they can show an answered task that is older than that.
- The detail route does not check the id. An id that the create route refuses is simply a task that does not exist.
- The loops route has its own limit of 120 per minute. It takes `server_time` from `time.time()` and reads no monotonic clock.

### Image

- `<int:index>` takes one or more Unicode decimal digits, so `007` and `٠` both work. `int()` refuses a number of more than 4300 digits, so Flask has no route for it. `-1`, `+1`, `1_0`, ` 0`, `0.png` and `²` have no route either. An empty index, as in `/api/tasks/x/images/`, has none.
- `<task_id>` takes one character or more. `/api/tasks//images/0` has no route. The router of axum would take the empty segment, so the handler checks it.
- An index past the end, a slot that holds no image and an unknown task give the same 404.
- The Content-Type is what Werkzeug writes for the stored MIME type, so `image/svg+xml` gets `; charset=utf-8`. The answer has `Cache-Control: private, max-age=3600` and `Content-Disposition: inline`.
- A task named `export` is out of reach of the detail route, but `/api/tasks/export/images/0` is the image route.
- The view has no `try`. A failure ends in the generic 500 page and not in the JSON error.

### Export

- The checks run in this order: `format`, `include_images`, `since`. A bad `format` wins over a bad `since`. `include_images` never fails.
- `format` is the first value of the key, lower cased, then stripped. An empty value means `json`. A value of blanks is an error. `JSON`, ` markdown ` and a spelling with the Kelvin sign for `k` are accepted. `md` is not.
- `include_images` follows `parse_bool_query` with the default `true`. A word that the list does not hold, and an empty value, are `true`.
- `since` is stripped. A blank value means no filter. A trailing `Z` becomes `+00:00`. A time with no offset counts as UTC. An offset stays in the `since` that the answer echoes.
- A date followed by `Z` is accepted, as in `since=2024-01-15Z`. The rewrite gives `2024-01-15+00:00`, and Python reads the `+` as the separator between the date and the time `00:00`.
- A raw `+` in the query is a space, so `since=2024-01-15T00:00:00+00:00` is invalid. The client must send `%2B`.
- The accepted forms are those of `datetime.fromisoformat` of Python 3.13: compact dates, week dates, a comma for the fraction, any one character as the separator and offsets with seconds.
- The filter keeps a task that was created or answered at `since` or later. `stats` still counts the whole queue, and `incremental` is `true`.
- The JSON file is written with `ensure_ascii=False` and `indent=2`. The keys keep the order of the Python dict and the text has no final newline. The Content-Type is `application/json`.
- The Markdown file has the Content-Type `text/markdown; charset=utf-8` and ends with one newline. The line of a task has the dash U+2014 between the id and the status.
- The file name is `ai-intervention-agent-tasks-<UTC stamp>.json` or `.md`. The stamp is `%Y%m%dT%H%M%SZ` of the moment of the export.
- `exported_at` comes from `isoformat()`. It has no fraction when the microseconds are 0.
- `Server time` and `Deadline epoch` in the Markdown file are Python float texts, for example `1700000000.25`.
- The Markdown file writes the prompt inside a fence, the id inside a code span and each option on one line, so a task cannot forge a heading or close a fence.
- Without `include_images` a result whose `images` is a list loses the `data` of each image that is an object. The key `images_stripped` is set to `true` and goes at the end, unless the result had it. A result with no list of images stays as it is.

### Known gap

`tasks_read_image_bad_index` is in `contract/pending.txt`. Flask has no route for `/api/tasks/x/images/abc` or for an empty task id. It answers the plain 404 page, does not count the request against a limit and sends no `X-RateLimit` header. The Rust router has the route, so the 404 comes from the handler, and the request counts and carries the headers. A route cannot tell the pipeline that no route matched, because `NotMatched` is private to `pipeline.rs`. The fix is for the web core: make `NotMatched`, or a helper that builds it, visible to the route modules, so that `image.rs` can refuse the probe.

## Tests and vectors

The behavior in this map is replayed against vectors that the Python code wrote. Re-record one with `PYTHONPATH=src "$AIIA_ORACLE_PYTHON" tools/golden/vectors/<name>.py`. The output is the same bytes on every run.

| Vector file | Recorder | Replay | What it holds |
| --- | --- | --- | --- |
| `tasks_read_helpers.json.gz` | `tasks_read_helpers.py` | `tests/vectors_tasks_read_helpers.rs` | nine sets: task ids, fences and code spans, list items, bool words, `since`, `modified`, image stripping, `json.dumps` with `indent=2`, and the cut of a prompt |
| `tasks_read_routes.json.gz` | `tasks_read_routes.py` | `tests/tasks_read_routes.rs` | eleven scripts of queue steps and requests, 344 requests in all, with what the Flask app answered: status, selected headers and body text |

The recorder builds the real `WebFeedbackUI` app on the queue of the `_tasks_harness`. The harness clock stands in for `time.time()`, `time.monotonic()` and `datetime.now()` in `web_ui_routes/task.py`, so every number in a body is the same on each run.

`tests/tasks_read_routes.rs` builds the router with an `AppState` whose queue it fills through the Rust queue API. It sends each recorded request in process and compares the status, the headers that matter and the body text, so the key order counts. Python's run has the rate limiter off. The Rust limiter has no switch, so a script without `limiter` gets a new app for each request. The script `limits` keeps one app.

The `OPTIONS` answers are not in the vector, because Flask lists the methods of an automatic `Allow` header in set order, which changes with the hash seed of the process. The contract run compares `Allow` as a set.

| Scenario | What it covers |
| --- | --- |
| `tasks_read_empty_queue` | the five routes on an empty queue, `HEAD`, a query on the list, odd ids and digits, and the HTML 404 |
| `tasks_read_export_options` | every spelling of `format`, `include_images` and `since` that is valid |
| `tasks_read_export_errors` | both 400 answers and the order of the checks |
| `tasks_read_methods` | methods other than GET on the loops, export, detail and image routes |
| `tasks_read_paths` | slashes, case, encoded slashes, dots, NUL, invalid UTF-8 and a very long id |
| `tasks_read_rate_limit` | the limit of 30 on the export, which counts bad requests and `HEAD`, and the separate counts of the other routes |

Six scenarios wait in `contract/pending.txt`. Five need `POST /api/tasks` or the submit route from `tasks-write`: `tasks_read_after_create`, `tasks_read_after_answer`, `tasks_read_loops`, `tasks_read_ids` and `tasks_read_list_methods`. The sixth is the Known gap. Each has a comment line with its reason.
