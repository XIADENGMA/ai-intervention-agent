# Brief W17: notification routes, settings and feedback prompts

Slice name: `notify-settings`. Branch: `rust-rewrite-notify-settings`. Read `routes-common.md` too.

## Goal

Port the routes that read and write the notification settings and the feedback prompt settings.

## Routes and Python

`web_ui_routes/notification.py` (read the whole file once; the other half goes to `notify-send`) and `web_ui_routes/_config_persistence.py`:

- `POST /api/update-notification-config` (`:637-1181`, the longest view: every field, its validation, its coercion, the Bark options, what is saved and what is applied live).
- `GET /api/get-notification-config` (`:1181-1332`).
- `GET /api/get-feedback-prompts` (`:1332-1471`).
- `POST /api/update-feedback-config` (`:1471-1705`).
- `POST /api/reset-feedback-config` (`:1705-1808`).
- Read `api/config.md` for `ConfigHandle` (snapshot, update, section writes that keep comments), `api/notify.md` for the manager's settings refresh, `web_ui_validators.py` (ported by the config worker), `bark_options.py` (ported: `notify/bark_options.rs`), and `prompt_switching.py` if it is used.

## Rust modules you own

`crates/ai-intervention-agent/src/web/routes/notify/{config_get,config_update,feedback_prompts,feedback_config}.rs` and `web/config_persistence.rs`. Name your router function `settings_router`. The `notify-send` worker adds other modules to `routes/notify/mod.rs`: keep your lines to the module list and your router function.

## Details that need care

- Values arrive as JSON of any type and go through `bool()`, `int()`, `float()`, `str()` in Python, often with a fallback to the old value. Take `serde_json::Value` and port each coercion by hand with `pycompat`, as in `notify/bark_options.rs`. Write a structured generator for each field's edge values.
- What is written to the config file (comments kept, key order, formatting of numbers and strings) must equal what Python writes: compare the file text after the same request in a scenario step that reads it back (`GET /api/get-notification-config` is not enough: add a harness step that returns the config file text if one does not exist yet, in `aiia-contract`).
- Which changes the manager applies at once (refresh of settings, retract of pending pushes, stats), and in which order.
- Error texts and codes per invalid field.

## Tests you must write

Vectors for each coercion and validation helper; scenarios (`notify_settings_*`) for every field, every invalid value type, every status code, reset behavior, and the persisted file text; unit tests with a fake manager.

## Out of scope

The sending routes of `notify-send`, config file layout code (the config slice).
