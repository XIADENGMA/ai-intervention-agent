# API map: notify

Slice `notify`, branch `rust-rewrite-notify`. The Rust code is in `crates/ai-intervention-agent/src/notify/`. Paths below start at `ai_intervention_agent::notify`.

Each table lists every module-level name of a Python file, and every method of its classes, with the Rust counterpart or "dropped" and the reason. A name that starts with an underscore is private in Python. Its Rust counterpart is private too unless the table says otherwise.

How to read the Rust side:

- The manager is a plain handle. `NotificationManager` is `Clone`, and the application owns one (in `AppState`). There is no global.
- An immediate send runs inside `send_notification(...).await`, as Python runs it in the thread of the caller. A delayed send and a retry run on a tokio timer task.
- Time comes from a `Clock`. Random values come from an `Entropy`. Both are constructor arguments, so a test drives the manager on tokio's paused clock.
- A channel does not change the event. It returns a `Delivery { ok, metadata }` and the manager writes the metadata keys into the event after the send.
- The settings are shared through `SettingsHandle`. Every write goes through `settings::normalize`, which holds the validators of the Python `NotificationConfig`.

## `notification_models.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `NotificationType` | `models::NotificationType` | Variants `Web`, `Sound`, `Bark`, `System`. `as_str()` gives the value text. `from_value(&str)` is `NotificationType(text)`. `ALL` lists the four in order. |
| `NotificationTrigger` | `models::NotificationTrigger` | Five variants, same helpers. The manager sends `Immediate` and `Delayed` only. The other three are queued and never sent. |
| `NotificationPriority` | `models::NotificationPriority` | Four variants, same helpers. Stored on the event and read by nobody, as in Python. |
| `NotificationEvent` | `models::NotificationEvent` | Fields in the Python order. `retry_count` and `max_retries` are private and written through `set_retry_count` and `set_max_retries`, which clamp to 0..100 as `validate_assignment` does. `new(id, title, message, trigger, timestamp)` takes the Python defaults. |
| `NotificationEvent.coerce_none_metadata` | dropped | `metadata` is a `Map`, never `None`. The caller of `NotificationRequest` passes an empty map. |
| `NotificationEvent._clamp_retry_count` | `models::clamp_retry_count`, `NotificationEvent::set_retry_count` | A value that `int()` cannot read gives 0. |
| `NotificationEvent._clamp_max_retries` | `models::clamp_max_retries`, `NotificationEvent::set_max_retries` | A value that `int()` cannot read gives 3. `models::RETRY_LIMIT` is the 100. |
| `NotificationEvent.model_dump(mode="json")` | `NotificationEvent::to_json` | Used by the in-flight file. |

## `notification_providers.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | No module logger object. |
| `_BARK_CLICK_URL_SCHEME_RE`, `_is_acceptable_bark_click_url` | `urls::is_acceptable_bark_click_url` | Follows the `$` rule that allows one final newline. |
| `_stripped` | `pycompat::strip` | Python `str.strip()` white space. |
| `_bark_url_is_loopback` | `urls::bark_url_is_loopback` | Also `urls::is_loopback_url`, the `server_config.is_loopback_url` that it calls. |
| `_LazyHttpx`, `httpx` | dropped | Python delays the import of `httpx` for start-up time. Rust links `reqwest` and has nothing to delay. |
| `_BarkSafeFormatDict` | `template::render_bark_url_template` | A name that is not in the parameters stays as `{name}`. |
| `_BARK_TEMPLATE_FORMATTER` | `template::render_bark_url_template` | A port of `string.Formatter.vformat`: `MarkupIterator`, field names, the format-spec mini-language of `str`. Attribute access in a field is a failure. |
| `_coerce_bark_format_value` | `template::coerce_bark_format_value` | |
| `render_bark_url_template` | `template::render_bark_url_template` | Any failure gives an empty string. |
| `BaseNotificationProvider` | trait `providers::NotificationProvider` | `notification_type()`, `send`, `close`, plus `retract_in_background`, `retract` and `wait_for_retractions` with defaults that do nothing. |
| `BaseNotificationProvider.__init__(config)` | constructor of each provider | A provider takes a `SettingsHandle`, so it sees the settings now and not the ones at its creation. |
| `BaseNotificationProvider.send` | `NotificationProvider::send` | Returns `Result<Delivery, ProviderError>`. `Delivery.ok` is the bool of Python. `Err` is an exception that escaped `send`. |
| `BaseNotificationProvider.close` | `NotificationProvider::close` | |
| `WebNotificationProvider` | `providers::web::WebNotificationProvider` | |
| `WebNotificationProvider.register_client` | `register_client(client_id, info)` | |
| `WebNotificationProvider.unregister_client` | `unregister_client(client_id)` | |
| `WebNotificationProvider.send` | `NotificationProvider::send` | Writes `web_notification_data` into the metadata through `Delivery`. |
| (client list, an attribute in Python) | `WebNotificationProvider::clients()` | |
| `SoundNotificationProvider` | `providers::sound::SoundNotificationProvider` | |
| `SoundNotificationProvider.send` | `NotificationProvider::send` | Writes `sound_notification_data`. |
| `BarkNotificationProvider` | `providers::bark::BarkNotificationProvider` | `new(settings, clock)`. Uses `reqwest`. |
| `BarkNotificationProvider._RESERVED_KEYS`, `_ALLOWED_METADATA_KEYS` | consts in `providers/bark.rs` | Private. |
| `BarkNotificationProvider._APNS_DEVICE_URL_RE`, `_LONG_HEX_RE`, `_BRACKET_TOKEN_RE` | private fns in `providers/bark.rs` | Hand-written scanners with the Unicode `\w` of Python. |
| `BarkNotificationProvider._sanitize_error_text` | `providers::bark::sanitize_error_text` | Public so that the routes can cut tokens out of their own error texts. |
| `BarkNotificationProvider.__init__` | `BarkNotificationProvider::new` | |
| `BarkNotificationProvider.close` | `NotificationProvider::close` | A closed provider still sends, as in Python. |
| `_validated_payload` | `validated_payload` | |
| `_apply_click_action` | `apply_click_action` | |
| `_click_url`, `_click_url_from_event`, `_click_url_from_template` | `click_url`, `click_url_from_event`, `click_url_from_template` | |
| `_copy_text` | `copy_text` | |
| `_apply_metadata_fields` | `apply_metadata_fields` | |
| `_timeout_seconds` | `timeout_seconds` | |
| `_handle_response` | `BarkNotificationProvider::handle_response` | `Answer::text` follows `response.text`: the charset of `Content-Type` for latin-1 and ascii, UTF-8 otherwise, with replacement characters. |
| `_retractable_task` | `retractable_task` | |
| `_request` | `post` | Builds the address as `httpx` does (`httpx_url::parse`), retries a failed connection three times with the backoff of `httpx.HTTPTransport(retries=3)`, never uses a proxy from the environment, and follows no redirect. |
| `_status_may_have_reached`, `_error_may_have_reached` | `status_may_have_reached`, `SendFailure::from_reqwest` | Both feed `SendFailure.may_have_reached`, which tells the ledger whether a delete is due. |
| `_post_for_task` | `post_for_task` | |
| `_delete_push` | `delete_push` | |
| `retract` | `NotificationProvider::retract` | |
| `retract_in_background` | `NotificationProvider::retract_in_background` | `Err` stands for the `RuntimeError` of a thread that cannot start. |
| `_retract_thread` | a tokio task inside `retract_in_background` | |
| `wait_for_retractions` | `NotificationProvider::wait_for_retractions` | A task that is still running after the wait is forgotten, as Python forgets its thread. |
| `send` | `NotificationProvider::send` | |
| `SystemNotificationProvider` | `providers::system::SystemNotificationProvider` | `new()` uses `notify-rust` through `OsNotifier`. `with_notifier` takes a fake for tests. |
| `SystemNotificationProvider.__init__`, `_check_system_support` | `new`, `supported()` | See Quirks in the report: Python decides `supported` when it is built, Rust learns it on the first failure. |
| `SystemNotificationProvider._DISPLAY_DURATION_SECONDS` | `DISPLAY_DURATION` (private) | 10 s. |
| `SystemNotificationProvider.send` | `NotificationProvider::send` | |
| `create_notification_providers(config)` | `providers::create_notification_providers(&SettingsHandle, &Arc<dyn Clock>)` | Returns an `IndexMap` of trait objects. |
| `initialize_notification_system(config)` | `NotificationManager::initialize_notification_system` | Registers on this manager, not on a global. |

## `notification_manager.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | |
| `_AS_COMPLETED_TIMEOUT_BUFFER_SECONDS` | `ROUND_TIMEOUT_BUFFER` (private) | 5 s. |
| `_MISSING_STATS_FIELD` | dropped | A sentinel for a stats dictionary with no `providers` key. `Stats.providers` is always there. |
| `_NOTIFICATION_LATENCY_INF_BUCKET` | `stats::LatencySnapshot` | The last bucket has the bound `f64::INFINITY`. The `"+Inf"` text is for the route that serves it. |
| `_new_provider_stats` | `stats::ProviderStats::default()` | |
| `_get_or_create_provider_stats` | `stats::Stats::provider(name)` | |
| `_INFLIGHT_FILE_NAME`, `_INFLIGHT_SCHEMA_VERSION`, `_INFLIGHT_TTL_SECONDS` | `inflight::FILE_NAME`, `SCHEMA_VERSION`, `TTL_SECONDS` | |
| `_COMPACT_JSON_SEPARATORS` | `pyjson::dumps_compact` | |
| `_get_inflight_file_dir` | constructor argument `inflight_dir` | `None` turns the file off. |
| `_interpreter_is_exiting` | dropped | A guard against starting threads while Python shuts down. Tokio tasks end with the runtime. |
| `_NOTIFICATION_WORKER_COUNT` | `manager::WORKER_COUNT` | 4. |
| `_RETRY_DELAY_JITTER_RATIO` | `RETRY_JITTER_RATIO` (private) | 0.5. |
| `_SENDING_TYPES`, `_deciding_types` | `SENDING_TYPES`, `deciding_types` (private) | |
| `NotificationConfig` | `config::NotificationConfig` and `settings::normalize` | The typed section is the config worker's. `normalize` holds the validators. |
| `NotificationConfig.SOUND_VOLUME_MIN`, `SOUND_VOLUME_MAX`, `BARK_ACTIONS_VALID` | `settings::normalize` and `BARK_ACTIONS` (private) | |
| `NotificationConfig.clamp_sound_volume`, `coerce_retry_count`, `coerce_retry_delay`, `coerce_bark_timeout`, `strip_bark_text`, `normalize_bark_option`, `validate_bark_action`, `warn_bark_config`, `_is_valid_url` | `settings::normalize` | One function. It never fails: a value that it cannot keep takes the default of its field. |
| `NotificationConfig.from_config_file` | dropped | The config worker builds the typed section from the file. |
| `NotificationConfig.trigger_delay`, `fallback_enabled` | `manager::ManagerOptions` | The two settings that the config file does not hold. |
| `NotificationManager.__new__`, `__init__`, `_instance`, `_lock` | `NotificationManager::new`, `with_parts` | No singleton. `new(settings, clock, inflight_dir)` is the normal call. `with_parts` also takes an `Entropy` and `ManagerOptions`. |
| `reset_for_testing`, `_create_test_instance` | dropped | A constructor with its dependencies does the job. |
| `_config_cache_epoch`, `_config_file_mtime` | dropped | State of `refresh_config_from_file`. |
| `register_provider` | `NotificationManager::register_provider` | An old provider is closed unless it is the same object. |
| `_safe_close_provider` | `NotificationProvider::close` | `close` cannot fail in Rust. |
| `_DEFAULT_LATENCY_BUCKETS_SECONDS`, `_DEFAULT_LATENCY_BUCKET_COUNTS` | `stats::LATENCY_BUCKET_BOUNDS` | |
| `_record_provider_latency_bucket` | `stats::LatencyHistogram::record` | A negative duration is dropped. |
| `get_provider_latency_histograms_snapshot` | `NotificationManager::get_provider_latency_histograms_snapshot` | `IndexMap<String, LatencySnapshot>`. |
| `add_callback(event_name, callback)` | `NotificationManager::add_callback(&str, Callback)` | A `Callback` takes a `&Notice`. |
| `trigger_callbacks(event_name, *args)` | private `Inner::trigger_callbacks` | Only the manager triggers. The three names are `Notice::name()`. A callback that panics does not stop the others. |
| `send_notification(...)` | `NotificationManager::send_notification(NotificationRequest).await` | Returns the event id, or an empty string when nothing was done. |
| `_mark_event_finalized` | `Inner::mark_event_finalized` | |
| `_schedule_retry` | `Inner::schedule_retry` | |
| `_inflight_file_path` | `InflightStore::path` | |
| `_track_event_inflight`, `_untrack_event_inflight`, `_persist_inflight_unlocked` | `Inner::track_inflight`, `untrack_inflight`, `persist_inflight` | |
| `_load_persisted_inflight_events` | `InflightStore::load(now)` | Called once by the constructor. The result is `inflight_seen_at_startup` in the status. |
| `_process_event` | `Inner::process_event` | |
| `_send_single_notification` | `Inner::send_single` | |
| `retract_task(task_id, timeout)` | `NotificationManager::retract_task(&str, Option<Duration>).await` | |
| `wait_for_retractions(timeout)` | `NotificationManager::wait_for_retractions(Duration).await` | |
| `_handle_fallback` | `Inner::handle_fallback` | |
| `shutdown(wait, grace_period)` | `NotificationManager::shutdown(wait, grace).await` | Cancels the timers, drops the sends that wait in line, closes and unregisters the providers. A round that has a dropped send waits for its deadline, as Python does. Safe to call twice. |
| `restart` | `NotificationManager::restart` | Does nothing unless the manager was shut down. Does not register the providers again. |
| `get_config` | `NotificationManager::config()` | Returns the settings now as an `Arc`. |
| `refresh_config_from_file` | `NotificationManager::apply_config(NotificationConfig)` | The config layer decides when the file changed and calls this with the new section. The mtime and epoch bookkeeping is dropped. |
| `update_config(**kwargs)` | `NotificationManager::update_config(edit)` | `edit` changes a copy. The caller saves the file. |
| `update_config_without_save(**kwargs)` | `NotificationManager::update_config(edit)` | Same function. |
| `_restore_config_values` | dropped | Python rolls back when a validator raises. The typed section holds no value that can fail, so nothing needs a rollback. |
| `_update_bark_provider` | `Inner::update_bark_provider` | Runs when `bark_enabled` changes. |
| `_save_config_to_file` | dropped | The caller of `update_config` saves. |
| `get_status` | `NotificationManager::get_status() -> serde_json::Value` | The key order of Python is kept. |
| `notification_manager` (global) | dropped | `AppState` owns the manager. |
| `_ATEXIT_GRACE_PERIOD_SECONDS`, `_shutdown_global_notification_manager` | dropped | The process calls `shutdown(false, grace)` itself when it exits. |

## `bark_retract.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `PUSH_ID_PREFIX`, `PUSH_ID_DIGITS`, `SENT_MAX`, `ENDED_MAX`, `ENDED_TTL_S` | `retract::PUSH_ID_PREFIX`, `PUSH_ID_DIGITS`, `SENT_MAX`, `ENDED_MAX`, `ENDED_TTL_S` | |
| `push_id` | `retract::push_id` | |
| `Target` | `retract::Target` | `new(url, device_key)`. |
| `_Sent`, `_Sent.targets_to_delete` | private `Sent`, `targets_to_delete` | |
| `RetractionLedger.__init__` | `RetractionLedger::new(clock)`, `with_limits(clock, Limits)` | `Limits` exists so that a test can use small caps. |
| `RetractionLedger._forget_stale` | `forget_stale` (private) | |
| `RetractionLedger.begin` | `RetractionLedger::begin` | |
| `RetractionLedger.finish` | `RetractionLedger::finish` | |
| `RetractionLedger.retract` | `RetractionLedger::retract` | |

## Helpers that Python does not have

| Rust | Purpose |
| --- | --- |
| `manager::NotificationRequest` | The arguments of `send_notification` as a struct, with `new(title, message)` and `priority_text`. |
| `manager::Notice` | What a callback is told: `Sent { event, success_count }`, `RetryScheduled { event }`, `Fallback { event }`. |
| `manager::ManagerOptions` | `trigger_delay` and `fallback_enabled`. |
| `entropy::Entropy`, `SystemEntropy` | The event id suffix and the retry jitter. A test scripts them. |
| `settings::SettingsHandle` | The shared, normalized settings. `snapshot()` and `replace()`. |
| `stats::Stats`, `ProviderStats`, `LatencyHistogram` | The counters of `get_status` and their rounding (`round` of Python, half to even on the exact binary value). |
| `inflight::InflightStore`, `utc_isoformat` | The in-flight file and the time stamp inside it. |
| `httpx_url::parse` | The address of a push as `httpx` reads it. |
| `providers::Delivery`, `ProviderError` | The answer of a channel and an exception that escaped it. |
