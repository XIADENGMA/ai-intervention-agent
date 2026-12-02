# Brief W12: task read routes

Slice name: `tasks-read`. Branch: `rust-rewrite-tasks-read`. Read `routes-common.md` too.

## Goal

Port the routes that read tasks, and the helpers that serialize a task for the page and for exports.

## Routes and Python

`web_ui_routes/task.py`: the constants and helpers at `:60-150` and `:290-390` (`TASK_ID_MAX_LENGTH`, `_task_id_unusable_reason`, the Markdown helpers, `_parse_bool_query`, `_parse_since_iso`, `_task_modified_since`, `_strip_images_from_result`), and the views `GET /api/tasks` (`:1020-1180`), `GET /api/loops` (`:1180-1321`), `GET /api/tasks/export` (`:1321-1707`), `GET /api/tasks/<task_id>` (`:2116-2284`), `GET /api/tasks/<task_id>/images/<int:index>` (`:2284-2328`). Read the whole file once so that you know which helpers the write routes also need: they will import your serializer. Read `api/tasks.md` for the Rust task queue and `web_ui_routes/_task_answer.py` (ported in `tasks/answer.rs`).

## Rust modules you own

`crates/ai-intervention-agent/src/web/routes/tasks/` (`mod.rs`, `list.rs`, `loops.rs`, `export.rs`, `detail.rs`, `image.rs`) and `web/task_view.rs` (the serializer and the query helpers, `pub` so that the write routes use them). Another worker adds the write routes to the same `routes/tasks/` directory later: keep `mod.rs` as a thin list of submodules and one `router()` function that returns the read routes.

## Details that need care

- The query parameters of the list route (status filters, `since`, pagination, the image stripping flag) and every validation error text. Task ids of 512 characters and odd Unicode.
- The export in each format: Markdown fences with more backticks than the text holds, line break handling, file name header, the `Content-Disposition` quoting.
- The image route: content type sniffing, cache headers, the index range check.
- The remaining-time numbers come from the monotonic reading of the state's clock: use `fuzzy` in scenarios for moving numbers.
- Python code walks live task objects. Rust gets `Arc<Task>` snapshots (see `api/tasks.md`).

## Tests you must write

Vectors for the helpers (task id check, Markdown helpers, `since` parsing, bool query parsing, image stripping), scenarios (`tasks_read_*`) for each route and error. Scenarios that need `POST /api/tasks` to create a task are pending until `tasks-write` lands. Until then, test the routes in-process: build the router with an `AppState` whose queue you fill through the Rust queue API, and compare the response bodies with what the Python serializer returns for the same task, recorded as vectors (a recorder that builds `Task` objects and calls the Python serializer).

## Out of scope

The write routes, the SSE bus, uploads.
