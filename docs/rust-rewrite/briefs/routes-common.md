# Common notes for the route briefs (wave 2)

Read this after `docs/rust-rewrite/worker-guide.md` and before your own brief.

## How a route module is written here

1. Read `crates/ai-intervention-agent/src/web/mod.rs`, `web/pipeline.rs`, `web/state.rs`, `web/routes/mod.rs`, `web/routes/health.rs` and `web/routes/auth.rs`. The request pipeline already does what Flask does around a view: the rate limit hook, the access list, the cross-origin check, the token wall, the routing errors (404, 405, with the right page or JSON) and the headers after a view. A route module holds only the view and its helpers.
2. A route opts into a rate limit through a `limiter::Policy`, the way the Python code uses `limiter.limit(...)`. Read the Python decorator and copy the numbers.
3. Request bodies come through `web::body` and `web::json` (bounded size, lone-surrogate scrub, Python-like errors). Do not parse a body with `axum::Json`.
4. Shared state is `web::state::AppState` (one `Arc`). It holds the config handle, the clock, the task queue (`tasks`), the notification manager (`notifier`), the limiter, and the event bus. Add a field to `Shared` only when your slice owns the new part. Keep the change to one field and its constructor line, so merges stay small.
5. Texts for users come from the i18n catalog (`crate::i18n`). Look at how `web/routes/auth.rs` picks the request language.
6. Responses keep the key order of the Python `jsonify` dicts. Build them with `serde_json::json!` and the `preserve_order` map, or with structs whose field order is the Python order. Compare bytes, not meaning.
7. A handler that touches the disk or the task queue snapshot file runs the blocking part through `tokio::task::spawn_blocking`.

## Scenarios

Name every scenario `<slice>_<case>`. A scenario that needs a route from a slice that is not merged yet goes into `contract/pending.txt` with the reason `needs <slice>`. Do not delete another slice's pending lines. The lead flips the lines after the merge. Cover every status code and every error text of the route. Scenarios start from a fresh server, so a route that needs a task creates it through the Python route in the recording and through the Rust route later: write the scenario in terms of HTTP steps only.

## Ports of Python helpers

Put a helper that has no HTTP in it in a module of its own with vectors (see the worker guide). The names of the Rust items stay close to the Python names, and the API map says where each Python name went.
