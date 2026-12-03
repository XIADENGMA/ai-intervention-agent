# Notify-settings slice: API map

This page maps the Python settings routes of the notifications and of the feedback prompts to their Rust port.

- Python: `web_ui_routes/notification.py` (the views `update_notification_config`, `get_notification_config`, `get_feedback_prompts_api`, `update_feedback_config` and `reset_feedback_config`, and the helpers above them) and `web_ui_routes/_config_persistence.py`.
- Rust: `crates/ai-intervention-agent/src/web/notify_settings.rs` (the rules), `web/config_persistence.rs` and the directory `web/routes/notify/` (`mod.rs`, `config_update.rs`, `config_get.rs`, `feedback_prompts.rs`, `feedback_config.rs`, `reply.rs`).
- Out of scope: the sending routes of `notify-send` (`/api/test-bark`, `/api/notify-new-tasks`, `/api/system/notifications/test`), the layout of `config.toml` (the config slice), and what follows a config change elsewhere (`service-web`).

## Wiring

`web/routes/mod.rs` declares `mod notify;` and merges `notify::settings_router()`. The `notify-send` slice adds its `sending_router` to the same `routes/notify/mod.rs`. That file is the one place where the two slices meet, so each keeps its own module lines and its own router function.

```rust
pub fn settings_router() -> Router<AppState> {
    Router::new()
        .route(config_update::PATH, config_update::route())
        .route(config_get::PATH, config_get::route())
        .route(feedback_prompts::PATH, feedback_prompts::route())
        .route(feedback_config::UPDATE_PATH, feedback_config::update_route())
        .route(feedback_config::RESET_PATH, feedback_config::reset_route())
}
```

A write route builds its method router with `limited(post(handler), policy)`. A read route uses `routes::get(handler, policy)`. A handler takes `State<AppState>` and `Extension<RequestFacts>`. The two updates also take `RequiredJsonObject` from `web::body`.

`state.config` is the `ConfigHandle` and `state.notifier` is the `NotificationManager`. Work that reads or changes them runs in `tokio::task::spawn_blocking`, because the config manager takes a lock and a change schedules the save. A panic on that thread is the uncaught exception of Python. The route answers `500` with its failure text. `reply.rs` holds the three helpers that every route here uses: the language of the answer, the `500` answer and the join of the blocking task.

## What changes for a caller

1. The rules are pure. `notify_settings.rs` turns a body and the section into a plan: `Refused`, `NothingToChange`, `Failed` or `Update`. A route reads the section, asks for the plan and carries it out. A recorded Python call can feed the plan functions without HTTP.
2. The JSON reader of the web core refuses `NaN`, `Infinity` and integers beyond 64 bits as `invalid_json`. Python reads them. Scenarios never send them, and the vectors carry such values as texts (decision D1).
3. The lazy-import globals of Python (`notification_manager`, `NotificationEvent`, `BarkNotificationProvider`, `_FEEDBACK_PROMPT_ROUTE_DEPS`) are gone. `state.notifier` and the constants of the config slice take their place. `NOTIFICATION_AVAILABLE` is always true, so the `ImportError` branch of the update route has no Rust twin.
4. The Rust web command builds its `ConfigHandle` without a manager (`main.rs`, `run_web`). A write then stays in memory and never reaches `config.toml`, and `persisted` cannot turn `false`. The `service-web` slice replaces that line. See Known gaps.

## Routes

| Python | Rust | Limit | Answer |
| --- | --- | --- | --- |
| `POST /api/update-notification-config` (`update_notification_config`) | `config_update.rs` | default | `{status, message}` |
| `GET /api/get-notification-config` (`get_notification_config`) | `config_get.rs` | default | `{status, config}` |
| `GET /api/get-feedback-prompts` (`get_feedback_prompts_api`) | `feedback_prompts.rs` | default | `{status, config, meta}` |
| `POST /api/update-feedback-config` (`update_feedback_config`) | `feedback_config.rs` | `30 per minute` | `{status, message}` |
| `POST /api/reset-feedback-config` (`reset_feedback_config`) | `feedback_config.rs` | `10 per minute` | `{status, message, defaults}` |

The default limit is 60 per minute and 10 per second. A named limit counts inside the route, so a request that fails there still counts, for example a body that is not JSON. The reset route reads no body, and it counts all the same. Each route has its own count.

A successful write adds `"persisted": false` when `on_disk_config_invalid()` is true. The file cannot be parsed then, so the change holds in memory only. The key is absent otherwise.

### Errors

| Case | Status | Body |
| --- | --- | --- |
| the body is empty, not JSON, or sent without a JSON content type | 400 | `{"error":"invalid_json","message":"Request body must be valid JSON, sent with Content-Type: application/json","status":"error"}` |
| the body is JSON but not an object | 400 | `{"error":"invalid_body","message":"Request body must be a JSON object, not an array or a single value","status":"error"}` |
| a value cannot be used | 400 | `{"error":"invalid_value","fields":["a","b"],"message":"Invalid value for: a, b","status":"error"}` |
| no field of the body is known | 200 | `{"message":"...","status":"success"}`, text by language (feedback: Chinese only) |
| a change is made | 200 | `{"message":"...","status":"success"}` plus `persisted` when it is `false` |
| a number of the body and the stored number cannot be read | 500 | `{"message":"Update failed","status":"error"}` |
| the config or the manager failed | 500 | `{"message":"Update failed","status":"error"}`, or `Failed to get config` on a read |
| a method other than the one of the route | 405 | the web core |
| over the limit | 429 | the web core |

The reset route has no 400, because it does not read the body. `fields` lists each name once, sorted. The texts follow the language of the request: `Accept-Language` first, then the setting `web_ui.language` unless it is `auto`, then English. A language that has no catalog (`fr`) falls through to that setting.

| Key | en | zh-CN | zh-TW |
| --- | --- | --- | --- |
| `notify.configUpdated` | Notification config updated | 通知配置已更新 | 通知設定已更新 |
| `notify.noUpdateFields` | No notification config fields to update were found in the request | 请求里没有要更新的通知配置字段 | 請求中沒有要更新的通知設定欄位 |
| `notify.invalidFieldValue` | Invalid value for: {fields} | 以下字段的值无效：{fields} | 以下欄位的值無效：{fields} |
| `notify.updateFailed` | Update failed | 更新失败 | 更新失敗 |
| `notify.getFailed` | Failed to get config | 获取配置失败 | 取得設定失敗 |

The feedback routes write three texts in Chinese, in the route, whatever the language: `无可识别的更新字段`, `反馈配置已更新` and `反馈配置已重置为默认值`. Only the refusal and the failure follow the language.

All JSON answers go through `errors::json`: sorted keys, compact, ASCII escapes and a final newline.

## Order of the update of the notifications

1. The body must be a JSON object. The web core answers the two `400` forms before the route runs.
2. The route reads the `notification` section with the `get_section` of the config manager. The result is validated and has every key of the section.
3. A text or pasted setting that holds a list or an object, and a Bark option that `bark_options::unusable_option_fields` refuses, make a `400`. Nothing is changed.
4. A body with no known key is a `200` that says so. Nothing is changed.
5. The numbers are read in the order of the table below. A number that cannot be read keeps the stored one. When the stored one cannot be read either, the route answers `500`.
6. The flags go to the manager, one by one. The first that Pydantic refuses stops the update and is the only name in `fields`. A `500` of step 5 wins over this `400`.
7. The notification manager takes the settings at once, through `update_config_without_save`. It validates the result and makes or removes the Bark channel when `bark_enabled` changed. It does not retract pending pushes, does not touch the stats and does not read the file again.
8. The section takes the change through `update_section("notification", whole section, save)`. The whole validated section with its defaults goes into memory. A call that changes no value saves nothing and runs no callback. Otherwise the callbacks run, and the file is written about three seconds later.
9. `persistence_note` adds `persisted: false` when the file is unusable.

The manager is changed before the section. When step 8 fails the manager keeps its new settings, as in Python.

### The settings

A request names a setting in the camelCase of the page (`webEnabled`) or in the snake_case of the file (`web_enabled`). The camelCase key wins when both are present. A key with the value `null` counts as given.

| Kind | Settings | Value |
| --- | --- | --- |
| Flag (9) | `enabled`, `web_enabled`, `auto_request_permission`, `macos_native_enabled`, `sound_enabled`, `sound_mute`, `mobile_optimized`, `mobile_vibrate`, `bark_enabled` | The manager accepts what Pydantic lax mode accepts: a bool, `0`, `1`, `0.0`, `1.0` and the words `0 f n no off false` and `1 t y yes on true` in any ASCII case, with no white space. The section gets the raw value. |
| Text (4) | `web_icon`, `sound_file`, `bark_action`, `bark_url_template` | `null` is `""`. Any other scalar is `str(value)`, so `true` is `True` and `1.5` is `1.5`. White space stays. |
| Pasted (3) | `bark_url`, `bark_device_key`, `bark_icon` | As text, then Python `strip()`. |
| Number (2) | `web_timeout` (1 to 600000), `sound_volume` (0 to 100) | `float()`, then the bound, then `int()`. A float is cut towards zero. |
| Bark options (11) | `bark_level`, `bark_volume`, `bark_sound`, `bark_call`, `bark_group`, `bark_is_archive`, `bark_ttl`, `bark_subtitle`, `bark_image`, `bark_markdown`, `bark_retract` | `bark_options::normalize_option`. A value it cannot use is refused. |

Nothing else is settable. `debug`, `system_enabled`, `retry_count`, `retry_delay` and `bark_timeout` are ignored, and a body with only those is a `200` that changes nothing.

| Field | Refused when | Name in `fields` |
| --- | --- | --- |
| a flag | the manager's rule refuses it: `null`, a list, an object, `2`, `"maybe"`, `" true"` | the manager's name of the first such flag in the order of the table. `auto_request_permission` is `web_permission_auto_request` there. |
| text or pasted | the value is a list or an object | the section key |
| a Bark option | `unusable_option_fields` names it | the section key |
| a number | never. The stored value stays. | none |

The volume is a percent in the page and in the file. The manager holds a ratio from 0.0 to 1.0, so it gets `volume / 100`, and the section gets the percent. A value that is no number keeps the stored percent.

## Order of the feedback routes

The update takes six fields, with the snake_case name only: `frontend_countdown`, `resubmit_prompt`, `prompt_suffix`, `resubmit_followups`, `resubmit_mode` and `prompt_suffix_presets`. The fields `backend_max_wait`, `skill_dirs`, `local_image_dirs`, `auto_resubmit_timeout` and `frontendCountdown` are ignored. A body with none of the six is a `200` with `无可识别的更新字段`.

1. Every field is checked before one is written. A `400` names all the bad ones, sorted, and changes nothing.
2. `frontend_countdown` reads like `int()`: `90`, `"90"`, `" 90 "`, `"1_000"`, `"٣٣"`, `90.9` and `true` work. `null`, a list, an object, `""`, `"x"`, `"1e2"` and `"nan"` are refused. A text of more than 4300 digits is refused.
3. `resubmit_prompt` and `prompt_suffix` take a text or `null`. A number, a bool, a list or an object is refused. A blank text is the default text. A longer text is cut to 100000 characters.
4. `resubmit_followups`, `resubmit_mode` and `prompt_suffix_presets` follow `config::prompt_switching`: `unusable_fields` refuses, the normalizers clean what is accepted.
5. A countdown of 0 or less is 0, which turns the countdown off. A positive one is held to 10 to 3600.
6. `update_section("feedback", whole section after the change, save)`. The note follows.

The reset does not read the body. It puts the section over nine defaults and keeps the other keys: `backend_max_wait` 600, `frontend_countdown` 240, `resubmit_prompt`, `resubmit_followups` `[]`, `resubmit_mode` `escalate`, `prompt_suffix`, `prompt_suffix_presets` `[]`, `skill_dirs` `["auto"]` and `local_image_dirs` `["auto"]`. The answer holds the same nine under `defaults`.

`GET /api/get-feedback-prompts` reads the section the way the MCP process reads it, so the page shows what the loop uses. A blank prompt is the default prompt. The lists and the mode are normalized. A countdown that `int()` cannot read is 240. The answer has `meta.config_file`, the absolute path of the config file, and `meta.override_env`, the name `AI_INTERVENTION_AGENT_CONFIG_FILE`.

## `notify_settings.rs` and `config_persistence.rs`

| Python | Rust | Notes |
| --- | --- | --- |
| the body of `update_notification_config` | `plan_notification_update(&Map, &Map) -> NotificationPlan` | `Update` holds `manager_arguments` in order and the whole `section`. `apply_to` makes the assignments to the manager's settings. |
| `field_specs` and the Bark option specs | `SETTINGS`, 29 entries | Each has the section key, the manager name, a rule and a setter. |
| `normalize_string`, `normalize_pasted_string` | the same names | |
| `normalize_sound_volume`, `normalize_web_timeout` | the same names, `Option<i64>` | `None` is the `500` case. |
| `_float_even_when_too_big` | `config::coerce::py_float` | Python reads an integer that is too large for a float as infinity. Rust never meets one, because the JSON reader refuses integers beyond 64 bits (D1). A text such as `"1e999"` is infinity in both. |
| `int(value)` | `python_int(&Value) -> Option<i128>` | Floats are cut. A text of more than 4300 digits is `None`. |
| the Pydantic bool of the manager | `pydantic_bool(&Value) -> Option<bool>` | The section model is looser (`SafeBool`) and is not used here. |
| the body of `update_feedback_config` | `plan_feedback_update(&Map, &Map) -> FeedbackPlan` | |
| the body of `get_feedback_prompts_api` | `feedback_prompts(&Map) -> Option<Value>` | `None` is a stored prompt that is no text, which Python cannot cut. |
| the `defaults` dict of `reset_feedback_config` | `feedback_defaults() -> Map` | Nine keys in the order of Python. |
| `persistence_note(config_mgr)` | `config_persistence::persistence_note(&ConfigHandle)` | `{"persisted": false}` or `{}`. |
| `config_mgr.get_section(name)` | `config_persistence::read_section(&ConfigHandle, name)` | Without a manager it reads the typed config. |
| `require_json_object`, `invalid_value_response` | `web::body::RequiredJsonObject`, `web::body::invalid_value_response` | They belong to the web core. |

## Behavior worth knowing

These are Python behaviors that the port keeps. Some look wrong. Each one is recorded in a vector or a scenario.

- The section keeps the raw value of a flag. `{"webEnabled": "no"}` writes `web_enabled = "no"` to the file, `soundMute: 1` writes `1` and `mobileVibrate: 0.0` writes `0.0`. A read gives a bool, because the section model reads `"no"` as `false`.
- The manager and the section read a flag by different rules. `" true"` and `2` are refused for the manager, where the section would read them.
- A refused flag names only the first failing one. A body with two bad flags says one.
- The route passes the whole section to `update_section`, not the changes alone. The first change also writes the keys that the file did not have, with their defaults. A key that no setting knows stays as it is.
- A body that sets the values it already has answers `200` and saves nothing.
- A number beyond the range goes to the bound. `web_timeout: 2500.9` is 2500. `"nan"` is no number, and the stored value stays.
- The feedback countdown takes `int()`, and the notification numbers take `float()`. `"1e3"` is a good `web_timeout`, and `"1e2"` is a bad `frontend_countdown`. `"inf"` is the top bound of `web_timeout` and `"-inf"` the bottom one.
- A prompt of `null` is accepted and becomes the default text. A prompt of `5` is refused.
- The reset keeps the body unread. A body of any kind, or none, gives the same `200`.
- The update of the feedback ignores `frontendCountdown`, as it ignores every key outside the six.
- The `Allow` header, the `HEAD` answers and the `404` of a trailing slash or a changed case come from the web core. All five paths agree with Flask.

### Unreachable over HTTP

- The `500` of an unreadable stored number needs a section that the validators let through. The vectors reach it at plan level with an injected section. No scenario can.
- A stored prompt that is no text makes the prompts route answer `500`. The section model reads prompts as text, so only a vector reaches it.
- A stored number beyond 64 bits counts as unreadable in Rust, because the typed config cannot hold it. Python reads it with `int()`. This is a known deviation. The validators clamp every such number first, so HTTP never meets it.

## Known gaps

Three scenarios wait in `contract/pending.txt`. Each has a comment line with its reason.

- `notify_settings_file_text` and `notify_settings_persist_failed` need `service-web`. `run_web` builds `ConfigHandle::new(...)`, so no write reaches the file and `persisted` never turns `false`. With `run_web` opening the file through `ConfigHandle::open`, as a local check, both pass. The fix belongs to the slice that owns `run_web`. Both entries leave the list when it lands.
- `notify_settings_file_reset` needs that wiring and a layout fix in `config/toml_engine.rs`. After the update wrote `prompt_suffix_presets` as a table array, the reset turns it into `[]`. Python writes the new key above the blank line that ends the section, and Rust writes it below. The text means the same. The scenario is the only one with this difference.

The callbacks that follow a config change are not part of this slice: the `config_changed` event and the sync of the task timeout. `ConfigManager` runs them after `update_section`, and `service-web` registers them.

`meta.config_file` of the prompts route falls back to the file that `AI_INTERVENTION_AGENT_CONFIG_FILE` names while the handle has no manager. With a manager it is the path of the manager.

## Tests and vectors

The rules are replayed against vectors that the Python code wrote. Re-record one with `PYTHONPATH=src "$AIIA_ORACLE_PYTHON" tools/golden/vectors/<name>.py`. The output is the same bytes on every run.

| Vector file | Recorder | Replay | What it holds |
| --- | --- | --- | --- |
| `notify_settings_update.json.gz` | `notify_settings_update.py` | `tests/vectors_notify_settings_update.rs` | 2592 calls of the update route: the body, the section before, the answer, the arguments of the manager, the section that was saved, the manager after and its providers. 1523 are `200`, 1066 are `400` and 3 are `500`. |
| `notify_settings_feedback.json.gz` | `notify_settings_feedback.py` | `tests/vectors_notify_settings_feedback.rs` | three sets: 861 updates (304 `200`, 557 `400`), 9 resets and 344 reads of the prompts (334 `200`, 10 `500`). |

Both recorders run the real `WebFeedbackUI` app under the Flask test client, through `tools/golden/vectors/_settings.py`. That module replaces `get_config()` with a `FakeConfig`. The fake serves the default sections with the overrides of the case and keeps what `update_section` was given. The module also gives the route a fresh `NotificationManager` with a spy on `update_config_without_save`. Each replay runs twice: through the plan functions, and through the router on a state whose config is in memory and whose manager has no providers. A `400` is compared with `manager_arguments` null, because the Python manager refuses the value itself and the Rust plan stops before it.

`tests/notify_settings_routes.rs` holds five more tests on the router: an update is read back and reaches the live manager, one refused field undoes the whole update, a key that no setting knows stays, a file that cannot be parsed is named in every change, and the two feedback routes count their limits apart. `tests/settings_support/mod.rs` builds the rig: an in-memory config or one on a broken file, and a `send` that adds the peer address and the host.

Four deliberate breaks show that the checks bite. Each was made, seen to fail and undone. Cutting a number with `round` fails the update replay. A countdown of 0 that is clamped to 10 fails both feedback replays, with 9 of 861 cases differing. A full stop added to the text of the nothing-to-change answer fails `notify_settings_read_defaults` and `notify_settings_bodies`. A limit of 31 in place of 30 fails the route test and `notify_settings_rate_limits`.

The contract harness has two additions from this slice. A scenario may set `config_text`, the exact text of `config.toml`, in place of the template and the overlay. A step `config_file` reads `config.toml`, or one section of it, as text. Both exist for the persisted-file checks.

| Scenario | What it covers |
| --- | --- |
| `notify_settings_read_defaults` | the two read routes on a fresh config, a body that names nothing, and the reset |
| `notify_settings_methods` | `HEAD`, `OPTIONS`, the wrong methods, a trailing slash and upper case on all five paths |
| `notify_settings_flags` | the nine flags with raw values of many types, in both name styles |
| `notify_settings_web_timeout`, `notify_settings_sound_volume` | the bounds, floats, numeric texts and values that cannot be read |
| `notify_settings_texts` | the four text and three pasted settings with padded, empty, non-ASCII and non-text values |
| `notify_settings_bark_options` | each of the eleven Bark options with good, odd and bad values |
| `notify_settings_bodies` | invalid JSON, arrays, scalars, empty, form and plain text bodies, duplicate keys and a charset, on the three write routes |
| `notify_settings_language_header`, `_language_zh_cn`, `_language_auto` | `Accept-Language` forms against the setting `web_ui.language` |
| `notify_settings_feedback_countdown` | `int()` reading, the off value and the clamp |
| `notify_settings_feedback_prompts`, `_feedback_lists` | prompts, mode, follow-ups and presets, each read back |
| `notify_settings_feedback_reset` | the reset after a custom state, with and without a body |
| `notify_settings_rate_limits` | the limits of 30 and 10, the default limits, and the separate counts |
| `notify_settings_file_text`, `_file_reset` | the text of `config.toml` after each write (pending) |
| `notify_settings_persist_failed` | a file that cannot be parsed (pending) |

Record all of them with `cargo xtask contract record notify_settings` and check with `cargo xtask contract verify notify_settings`. Each scenario runs twice on the oracle, and the record is refused when the runs differ. Sixteen of the nineteen pass on the Rust server. The other three are the pending ones above.
