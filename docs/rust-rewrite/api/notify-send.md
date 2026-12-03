# API map: notify-send

Slice `notify-send`, branch `rust-rewrite-notify-send`. The Rust code is in `crates/ai-intervention-agent/src/web/routes/notify/`. Paths below start at `ai_intervention_agent::web::routes::notify`.

The Python file is `src/ai_intervention_agent/web_ui_routes/notification.py`. This slice ports its lines 1-163, which hold the helpers, and the three routes that send a notification: `POST /api/test-bark` (lines 164-459), `POST /api/notify-new-tasks` (459-637) and `POST /api/system/notifications/test` (1808-2017). The other routes of the file read and write the notification settings. They belong to the slice `notify-settings`, which adds its own modules and its own router function to the same `mod.rs`.

Each table lists every module-level name of the Python file that this slice ports, and every route with its inner steps, with the Rust counterpart or "dropped" and the reason. A name that starts with an underscore is private in Python. Its Rust counterpart is private too unless the table says otherwise.

How to read the Rust side:

- `mod.rs` holds the module list and `sending_router()`. Each route goes through `limited(...)` with the policy that Python gives it.
- `web/routes/mod.rs` gets two lines outside the slice: `pub mod notify;` and `.merge(notify::sending_router())`. The slice `notify-settings` shares `routes/notify/mod.rs`, so a merge of the two branches may need a hand edit of the module list and of the merge line.
- A handler is thin. It reads the language, calls pure functions and makes one call into the notification manager. The test push is the exception: it builds a provider of its own, as Python does, and closes it once the answer is known.
- The pure functions are public so that a vector replay can feed them what Python saw. A function that decides takes the saved settings as a closure (`plan`), and the closure runs only where Python reads the settings file again.
- The manager API fits these routes as it is. The routes do not change the notify module.
- Answers go through `web::errors::json`, which writes the bytes of Flask's `jsonify`. Texts come from `i18n::get_locale_message`.

## Module level of `notification.py`

| Python | Rust | Notes |
| --- | --- | --- |
| module docstring | the doc comments of `mod.rs` and of each route module | |
| `NOTIFICATION_AVAILABLE` | dropped | Python probes with `find_spec` whether the notification modules can be found, and degrades when they cannot. The Rust binary links them, so the answers that only the probe could give never occur: `notify.systemUnavailable` as a 500, `notification_unavailable` and `notify.systemDegraded`. |
| `notification_manager` | `AppState::notifier` | A `NotificationManager` handle. The routes call `config()`, `apply_config` and `send_notification`. |
| `NotificationEvent` | `notify::models::NotificationEvent` | Built by `bark_test::test_event`. |
| `NotificationTrigger` | `notify::models::NotificationTrigger` | |
| `NotificationType` | `notify::models::NotificationType` | |
| `BarkNotificationProvider` | `notify::providers::bark::BarkNotificationProvider` | Built by `bark_test::send_test`. |
| `_FEEDBACK_PROMPT_ROUTE_DEPS` | dropped | A cache for the feedback prompt routes. Those routes are not part of this slice, and Rust has no imports to delay. |
| `get_config` | `AppState::config` | `config.snapshot()` is the typed configuration. The lazy proxy only served `mock.patch`. |
| `_get_feedback_prompt_route_deps` | dropped | See `_FEEDBACK_PROMPT_ROUTE_DEPS`. |
| `_ensure_notification_loaded` | dropped | Python delays the import of the manager for start-up time. Rust links it. |
| `_ensure_bark_provider_loaded` | dropped | Same. |
| `logger` | `tracing` macros | No module logger object. |
| `_float_even_when_too_big` | `helpers::float_even_when_too_big` | Returns `Result<f64, FloatError>`. `FloatError::Type` is Python's `TypeError` (`null`, a list, an object). `FloatError::Value` is its `ValueError` (a text that is no number). A bool is 0 or 1. The `OverflowError` branch has no use, because a JSON integer wider than 64 bits never reaches it (decision D1). No route of this slice calls it. It is here for the settings routes. |
| `NotificationRoutesMixin` | `sending_router` | One function that returns the `Router` of the three routes. |
| `NotificationRoutesMixin._setup_notification_routes` | `sending_router` | The settings routes of the same method belong to `notify-settings`. |

## Helpers that the routes call from other Python files

| Python | Rust | Notes |
| --- | --- | --- |
| `msg(key, **kwargs)` | `i18n::get_locale_message(key, lang, &[(name, value)])` | The language is read once per request by `helpers::request_language`: the `Accept-Language` header, then `web_ui.language`, then English. |
| `optional_json_object()` | `web::body::OptionalJsonObject` | A body that is missing, unreadable or no object is an empty object. |
| `require_json_object()` | `web::body::RequiredJsonObject` | 400 `invalid_json` or `invalid_body`. |
| `fields_that_are_not_text`, `invalid_value_response` | `web::body::{fields_that_are_not_text, invalid_value_response}` | |
| `bark_options.unusable_option_fields`, `BARK_OPTION_DEFAULTS`, `BARK_OPTION_NORMALIZERS` | `notify::bark_options::{unusable_option_fields, default_option, normalize_option, OPTION_KEYS}` | |
| `server_config.resolve_external_base_url()` | `base_url::resolve_external_base_url(&Config)` | The form without an argument, which is the only one the test push uses. The fallbacks of `.get(key, default)` are dropped, because the typed configuration always holds a value for each key. |
| `notification_manager.refresh_config_from_file()` | `helpers::refresh_settings(&AppState)` | Loads the `[notification]` section of the configuration handle into the manager with `apply_config`. |
| `time.strftime("%Y-%m-%d %H:%M:%S")` | `system_test::local_time_text` (private) | The local time of the machine, cut to the second. |
| `@self.limiter.limit("6 per minute")` | `Policy::Per("6 per minute")` | The other two routes use the default limits, `Policy::Default`. |

## `POST /api/test-bark`

Module `bark_test`. One push through a provider that lives for this request. The page tests what is typed in its boxes, saved or not.

| Python step | Rust | Notes |
| --- | --- | --- |
| route `test_bark_notification` | `bark_test::test_bark` | The handler. |
| `data = require_json_object()` | `RequiredJsonObject` | |
| the reads of `bark_url`, `bark_device_key`, `bark_icon`, `bark_action`, the trimmed `bark_url_template` | `bark_test::provider_config` | A `null` becomes empty text for `bark_url`, `bark_icon` and `bark_action`, where Python keeps `None`. |
| `fields_that_are_not_text(...)` and `unusable_option_fields(...)` | `provider_config` returns `Refusal::InvalidFields` | The answer is `invalid_value_response`. |
| the empty key check, with a trim | `Refusal::DeviceKeyEmpty` | 400 with `notify.deviceKeyEmpty`. |
| `test_url_template` with `aiia_test=1` | `bark_test::test_template` | The separator is `&` when the template has a `?`, else `?`. A template that holds `aiia_test=` stays as it is. |
| class `TempConfig` | the `NotificationConfig` that `provider_config` returns | It holds only what was typed. The saved `bark_timeout` and the retry numbers are not read, so the push waits 10 seconds and retries a refused connection as the provider does by default. |
| `resolve_external_base_url()` into `test_metadata["base_url"]` | `bark_test::test_event`, `base_url::resolve_external_base_url` | The key is left out when the address is empty. |
| `NotificationEvent(id=f"test_bark_{int(time.time())}", ...)` | `bark_test::test_event(base_url, lang, now_seconds)` | The clock is `AppState::clock`. |
| `BarkNotificationProvider(temp_config)`, `send`, `close` | `bark_test::send_test` | The metadata that the provider writes is applied to the event, where `answer` reads it. |
| success answer | `bark_test::answer(true, ...)` | 200 `{"status": "success", "message": ...}`. |
| failure answer with `bark_error` | `bark_test::answer(false, ...)` | 500. The detail is cut to 300 characters and gets `(HTTP n) ` in front when the server gave a status. Without a detail the message points at the settings. |
| `if not NOTIFICATION_AVAILABLE` and `except ImportError` | dropped | See `NOTIFICATION_AVAILABLE`. |
| the outer `except Exception` | `Err(ProviderError)` from `send_test` | 500 with `notify.testFailed`. |

## `POST /api/notify-new-tasks`

Module `new_tasks`. The MCP process calls it behind the token wall. The page no longer does.

| Python step | Rust | Notes |
| --- | --- | --- |
| route `notify_new_tasks` | `new_tasks::notify_new_tasks` | The handler. |
| `data = require_json_object()` | `RequiredJsonObject` | |
| `taskIds`, else `task_ids`, first 50 entries, text cut to 200 | `new_tasks::read_task_ids` | `null` and empty entries are dropped. A `taskIds` that is present and `null` does not fall back to `task_ids`. |
| `count` read with `int()`, falling back to the number of ids | `new_tasks::NewTasks::from_body`, `Count` | A bool counts. A float is cut towards zero. A float of 1e38 or more stays a float (`Count::Huge`), and the message prints its exact digits. |
| `notify.countZero` skip | `new_tasks::plan` returns `Plan::Skip` | Checked before the settings are read. |
| `refresh_config_from_file()` | the closure that `notify_new_tasks` gives to `plan` | |
| `notify.globalOff`, `notify.barkDisabled`, `notify.barkKeyEmpty` | `new_tasks::skip_reason` | In this order. The manager trims the key when it takes the settings, so a key of blanks is empty here. |
| title, message, `send_notification(...)` | `NewTasks::message`, `NewTasks::request` | Bark alone, `Immediate`, priority `normal`, metadata `source`, `event`, `count`, `task_ids`. |
| empty event id: `notify.notTriggered` | `new_tasks::answer("")` | |
| success answer | `new_tasks::answer(event_id, lang)` | 200 `{"status": "success", "event_id": ...}`. |
| skip answers | `new_tasks::skipped(key, lang)` | 200 `{"status": "skipped", "message": ...}`. |
| `notify.systemDegraded`, `except Exception` with `notify.triggerFailed` | dropped | `send_notification` returns an id and has no error path. |

## `POST /api/system/notifications/test`

Module `system_test`. Ops and monitoring call it. Each call that finds a channel on really sends one.

| Python step | Rust | Notes |
| --- | --- | --- |
| route `system_notifications_test` | `system_test::system_notifications_test` | The handler. Limited to six a minute. |
| `if notification_manager is None` | dropped | The manager is always there. |
| `data = optional_json_object()` | `OptionalJsonObject` | |
| `provider_raw` and `valid_providers` | `system_test::read_provider` | A value that is false in Python is `all`. The text is trimmed and lower-cased. |
| 400 `invalid_provider` | `system_test::invalid` | The message prints the sorted names and the value in Python notation. |
| `refresh_config_from_file()` | the closure that the handler gives to `plan` | Called after the provider is accepted. |
| `enabled_map` and `types` | `system_test::chosen_channels` | Order: bark, web, sound, system. Sound also needs `sound_mute` off. |
| `not cfg.enabled` | `Plan::Refused(DISABLED)`, `system_test::refused` | 200 with `success` false, before the channels are looked at. |
| `not types` | `Plan::Refused(NO_CHANNEL)` | |
| title and message with their defaults | `system_test::read_texts` | The default text names the local time of the request. |
| `send_notification(...)` | `Plan::Send`, then `state.notifier.send_notification(request)` | No trigger is given, so the default `Immediate` applies. Metadata `r141_self_test` and `provider_param`. |
| success answer | `system_test::sent(event_id, dispatched)` | An empty id is still a success. |
| the whole decision | `system_test::plan` | Returns `Plan::Invalid`, `Plan::Refused` or `Plan::Send`. |
| `except Exception` with `dispatch_failed` | dropped | `send_notification` has no error path. |
| `notification_unavailable` | dropped | See `NOTIFICATION_AVAILABLE`. |

## Quirks

- The test push ignores `notification.bark_timeout` and the retry numbers of the saved settings. It also ignores `notification.enabled` and `notification.bark_enabled`. The scenario `notify_send_test_bark` runs with both off.
- A device key of blanks in the saved settings is an empty key for `notify-new-tasks`, because the settings trim it when they load. The route skips with `notify.barkKeyEmpty`. The test push trims the key that the page typed and turns it away with a 400.
- A Bark server that answers the test push with HTTP 200 is a success, whatever the body says. A body that is no JSON, an empty body and a body with `code` 400 all count. The scenario `notify_send_test_bark` has one step for each.
- A refused connection and a connection that closes without an answer give the plain text `Could not send the Bark push. Check your Bark settings.`, because no reason reaches the answer. A 4xx or 5xx answer gives `Could not send the Bark push: (HTTP n) detail`.
- `notify-new-tasks` answers `success` as soon as the manager returns an id. Whether Bark took the push is not part of the answer.
- The text of the push for new tasks is Chinese in every language of the page.
- The self-test answers `success` with an empty `event_id` when the manager sent nothing.
- The six a minute of the self-test count a request that is turned away with a 400 as well.
- Decision D1: a body with an integer over 64 bits is invalid JSON in Rust. Python reads it. A count of that size gets a 400 here, and a float of that size is accepted.
- A count above the 64-bit range, which only a float can bring, goes into the Bark body as a float. Python writes the exact integer. The message text is the same, and the two bodies differ in length on the wire. The scenario `notify_send_new_tasks` uses 1e19, which still fits.
- `null` for `bark_url`, `bark_icon` and `bark_action` of the test push becomes empty text. The provider reads both alike.

## Tests

- Each module has unit tests for request building, the pure helpers and the answers.
- `tests/vectors_notify_send_*.rs` replay what Python did. The recordings are `contract/vectors/notify_send_*.json[.gz]` and the recorders are `tools/golden/vectors/notify_send_*.py`. The replays of the test push call the router in process, and the push goes to the fake Bark server of `aiia_contract::fake_bark`. The replays of the other two routes play the manager as Python's recorder did.
- `tests/notify_send_saved_settings.rs` gives the manager one set of settings, saves the opposite set in the configuration and calls the router in process. It shows that `notify-new-tasks` and the self-test read the saved settings again, which Python does with `refresh_config_from_file()`.
- The scenarios `notify_send_*` run Python and the Rust binary, each against a fake Bark server of its own, and compare the answers and the pushes that the fake saw. The system channel is off in every scenario, so no toast is raised.
