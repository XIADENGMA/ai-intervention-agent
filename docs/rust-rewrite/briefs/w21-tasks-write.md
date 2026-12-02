# Brief W21: task write routes and feedback routes

Slice name: `tasks-write`. Branch: `rust-rewrite-tasks-write`. Read `routes-common.md` too.

Start this slice after `tasks-read` and `uploads` are merged. The lead builds your branch from the merged tree.

## Goal

Port the routes that change tasks, and the routes that take the user's answer.

## Routes and Python

- `web_ui_routes/task.py`: `POST /api/tasks` (`:1707-2116`), `POST /api/tasks/<id>/extend` (`:2328-2556`, with the `COUNTDOWN_*` constants at `:60-85`), `.../freeze` (`:2556-2666`), `.../activate` (`:2666-2709`), `.../close` (`:2709-2778`), `.../submit` (`:2778-2987`). Use the serializer of `tasks-read` (`web/task_view.rs`) and the answer helpers of `tasks/answer.rs`.
- `web_ui_routes/feedback.py` (695 lines): `POST /api/submit` (`:121-395`), `POST /api/update` (`:395-670`), `GET /api/feedback` (`:670-695`).
- The upload reader and validator of the `uploads` slice (`web/uploads/`).
- The task queue API (`api/tasks.md`), the SSE bus (`web/sse/`), the notifier (`api/notify.md`: new-task notification and retract on answer), `prompt_switching.py`, and the Web UI content update path (`WebFeedbackUI.update_content` in `web_ui.py:1415`) that `/api/update` serves.

## Rust modules you own

`crates/ai-intervention-agent/src/web/routes/tasks/{create,extend,freeze,activate,close,submit}.rs` and `web/routes/feedback/{submit,update,get}.rs`. Add your routes to `routes/tasks/mod.rs` beside the read routes: keep your lines to the module list and one function `write_router`.

## Details that need care

- Task creation: validation of every field, the prompt image intake (`parse_prompt_images`), the deadline, `max_tasks`, the response when the queue is full, the notification trigger and its failure handling.
- Extend: the manual and typing reasons, the limits (3 manual extends, 30 typing extends, 10 to 300 seconds), the spacing between typing extends, the deadline arithmetic with the monotonic clock, the error codes.
- Submit: multipart and JSON bodies, size and image count limits, what is stored, what the SSE bus emits, the Bark retract, and the loop between `/api/submit` and `/api/tasks/<id>/submit`.
- Concurrency: two clients answer the same task at once. The queue's answer must be exactly once.

## Tests you must write

Scenarios (`tasks_write_*`) covering every route, status code and error text, with multipart uploads of real images (the contract harness may need a step kind for multipart bodies: add it if missing, with files described by name and a generator), and the flips of the pending lines of `sse` and `tasks-read` that needed these routes. Vectors for pure helpers. A race test with many parallel submits.

## Out of scope

Read routes, the SSE bus, the notify routes.
