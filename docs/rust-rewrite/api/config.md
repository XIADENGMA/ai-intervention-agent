# API map: config

Slice `config`, branch `rust-rewrite-config`. The Rust code is in `crates/ai-intervention-agent/src/config/`. Paths below start at `ai_intervention_agent::config`.

Each table lists every module-level name of a Python file, and every method of its classes, with the Rust counterpart or "dropped" and the reason. A name that starts with an underscore is private in Python. Its Rust twin is private too, unless the table gives a public path.

How to read the Rust side:

- The manager is a plain handle. `ConfigManager` is `Clone`, and a copy is another handle on the same manager. There is no global. Python had `config_manager = ConfigManager()` at import, `get_config()` that starts the watcher on first use, and an `atexit` hook. Rust has none of the three. The program calls `ConfigHandle::open(file)`, then `start_file_watcher(DEFAULT_INTERVAL)` on `handle.manager()` from a runtime, and `shutdown()` before it exits. A manager that loses its last handle runs `shutdown()` too, so a change that waits for its write is still written.
- One mutex guards all state. Python used an `RLock` and called public methods from inside the lock. The Rust steps take the locked state as an argument, so no step locks twice. The change callbacks run after the lock is released.
- Place and time come from arguments. `ConfigManager::open_in(file, &PathContext, clock, timers)` takes the platform, the environment, the working directory and the executable path in a `PathContext`, a `Clock` and a `Timers`. `open(file)` uses the real ones. Tests use `MapEnv`, `ManualClock` and `ManualTimers`.
- The three second wait before a save is a timer from `Timers`. A test fires it with `ManualTimers::fire_next()` and reads the waits with `pending_delays()`.
- The file watcher is a tokio task. `start_file_watcher` needs a runtime and returns an error without one. The wait between two looks goes through the `Pace` trait. `RuntimePace` sleeps on the runtime. A test hands out each look by hand.
- `ConfigHandle` is what the rest of the program reads. `snapshot()` gives an `Arc<Config>` that never changes under the reader. `subscribe()` gives a `broadcast::Receiver<ConfigChange>`. `ConfigHandle::new(Config)` and `Default` make a handle with no file, for tests of other parts.
- Settings travel as `serde_json::Value` inside the manager, as dicts did in Python. `sections::typed_config` builds the typed `Config` from sections that went through `validate_section`.
- A failure is a `ConfigError`. A function that Python lets raise returns `Result`. A function that Python answers with a log line and a default returns the default.

## `config_manager.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | No module logger object. |
| `_is_sensitive_config_key` | `redact::is_sensitive_config_key` | The narrow rule for log lines. |
| `_sanitize_config_value_for_log` | `redact::sanitize_config_value_for_log` | A secret shows as `<redacted>`. A text over 200 characters is cut. |
| `parse_jsonc` | `jsonc::parse_jsonc` | `jsonc::strip_jsonc` is the comment stripper that it calls. |
| `_path_contains_segment` | private `paths::path_contains_segment` | |
| `_REPO_PKG_LOCAL_MARKERS`, `_REPO_ROOT_MARKERS`, `_looks_like_repo_checkout` | private `paths::checkout_root` | The markers are `Cargo.toml` and `config.toml.default`. The search starts at the executable. Python looked for `server.py` beside the module and `pyproject.toml` above it. |
| `_path_under` | private `paths::path_under` | |
| `_is_isolated_install_runtime` | private `paths::is_isolated_install_runtime` | It tests the path of the executable. Python tested the module path for `site-packages` and the interpreter path for the rest. |
| `_is_uvx_mode` | `paths::is_user_mode` | Same rules in the same order. |
| `_macos_legacy_xdg_config_dir` | private `paths::macos_legacy_config_dir` | |
| `_retire_legacy_config_file` | private `paths::retire_legacy_config_file` | The new name is `<name>.migrated-<stamp>`. The stamp is UTC. Python used the local time. |
| `_migrate_legacy_config_to_standard` | private `paths::migrate_legacy_config_to_standard` | |
| `_files_have_same_content`, `_is_same_physical_file` | private functions of the same names in `paths.rs` | |
| `_resolve_standard_user_config_dir` | `paths::resolve_standard_user_config_dir` | |
| `find_default_config_template` | `paths::find_default_config_template` | `paths::DEFAULT_CONFIG_TEMPLATE` is the text of `config.toml.default`, built into the program with `include_str!`. |
| `_ABSENT_PATH_ERRNOS`, `_ABSENT_PATH_WINERRORS` | private `paths::is_absent` | |
| `_why_path_cannot_be_examined` | `paths::why_path_cannot_be_examined` | |
| `_config_file_from_env_override` | `paths::config_file_from_env_override` | |
| `find_config_file` | `paths::find_config_file(ctx, name, unix_seconds)` | `paths::is_explicit_config_path` is the `_explicit_path` test of the constructor. |
| `_get_user_config_dir_fallback` | `paths::fallback_user_config_dir` | |
| `ConfigManager` | `manager::ConfigManager`, also `config::ConfigManager` | The methods follow. |
| `ConfigManager._cache_epoch` | private field `State::epoch` | Read through `cache_epoch()`. |
| `ConfigManager.config_file` (attribute) | `ConfigManager::config_file()` | Returns a copy of the path. |
| `ConfigManager.__init__` | `ConfigManager::open`, `ConfigManager::open_in` | Neither starts the watcher. Python did not either. |
| `_get_default_config` | `sections::default_config` | |
| `_exclude_network_security` | crate private `manager::without_network_security` | Takes the map by value and returns it. |
| `_is_toml_file` | crate private `manager::is_toml` | |
| `_parse_config_content` | crate private `manager::parse_content` | TOML or JSONC by the suffix of the file name. |
| `_migrate_jsonc_to_toml` | private `Shared::migrate_jsonc_to_toml` | Lays the old data over the template with `toml_engine::overlay_on_template`. The old file is kept as `<name>.bak`. |
| `_load_config` | crate private `Shared::load_config` | A file that cannot be parsed sets the flag of `on_disk_config_invalid`. No copy of it is made. |
| `_config_file_has_content` | private `Shared::config_file_has_content` | |
| `_merge_config` | private `merge_config` | |
| `_create_default_config_file` | crate private `Shared::create_default_config_file` | |
| `_schedule_save` | crate private `Shared::schedule_save` | The wait is `SAVE_DELAY`, 3 seconds. |
| `_delayed_save` | private `Shared::delayed_save` | |
| `_set_config_value` | crate private `manager::set_config_value` | A path through a value that is not a table is `ConfigError::Other`, where Python raises `TypeError`. |
| `_save_config` | crate private `Shared::schedule_save` | Python's `_save_config` only calls `_schedule_save`. |
| `_json_to_save` | private `Shared::json_to_save` | |
| `_changed_on_disk_since_last_seen` | crate private `Shared::changed_on_disk_since_last_seen` | |
| `_save_config_immediate` | crate private `Shared::save_config_immediate` | |
| `_validate_saved_config`, `_validate_config_structure` | private `Shared::validate_saved_config`, crate private `manager::validate_config_structure` | |
| `get(key, default)` | `ConfigManager::get(key) -> Option<Value>`, `get_or(key, default)` | |
| `set(key, value, save)` | `ConfigManager::set` | Returns `Result`. |
| `update(updates, save)` | `ConfigManager::update(&Map, save)` | |
| `force_save` | `ConfigManager::force_save` | |
| `get_section(section, use_cache)` | `ConfigManager::get_section(section)` | `use_cache` is dropped with the cache. The section is validated on every call. |
| `_validate_section`, `_validate_without_unreadable_keys` | `sections::validate_section`, `sections::validate_section_detailed` | The detailed form also lists the keys that took their default. |
| `update_section(section, updates, save)` | `ConfigManager::update_section` | |
| `reload` | `ConfigManager::reload` | Does not run the callbacks, as in Python. |
| `invalidate_section_cache` | dropped | See "The section cache". |
| `cache_epoch` | `ConfigManager::cache_epoch() -> u64` | |
| `on_disk_config_invalid` | `ConfigManager::on_disk_config_invalid`, `ConfigHandle::on_disk_config_invalid` | |
| `invalidate_all_caches` | crate private `Shared::invalidate_all_caches` | Drops the 30 second copy of `network_security` and adds one to the epoch. |
| `get_cache_stats`, `reset_cache_stats`, `set_cache_ttl` | dropped | See "The section cache". |
| `get_all` | `ConfigManager::get_all` | |
| `_coerce_bool` | `netsec::manager_coerce_bool` | |
| `get_typed` | dropped | The four getters below hold its logic. Nothing else calls it. |
| `get_int`, `get_float`, `get_bool`, `get_str` | `ConfigManager::get_int`, `get_float`, `get_bool`, `get_str` | Bounds are `Option`. An integer beyond 64 bits is held to the range of `i64`. |
| `config_manager` | dropped | No global. |
| `_shutdown_global_config_manager` | dropped | The program calls `shutdown()`. |
| `get_config` | dropped | `ConfigHandle::open` is the way in. It does not start the watcher. |
| `_last_access_time`, `_last_save_time` (attributes) | dropped | Written, never read. |

## `config_modules/file_watcher.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | |
| `FileWatcherMixin` | `watcher.rs`, `impl ConfigManager` | |
| `_update_file_mtime` | crate private `Shared::update_file_mtime` | In `manager.rs`. |
| `start_file_watcher(interval)` | `ConfigManager::start_file_watcher(Duration)`, `start_file_watcher_with(Duration, Pace)` | Needs a tokio runtime. A file that is newer than what the manager read is read again before the task starts, as Python does. |
| `stop_file_watcher` | `ConfigManager::stop_file_watcher` | Python joined the thread for one second. Rust clears the flag and aborts the task, so a restart cannot bring the old task back. A look that is under way finishes. |
| `shutdown` | `ConfigManager::shutdown` | Writes what waits, stops the watcher, cancels the timer. Safe to call twice. Writes nothing when nothing waits. |
| `_file_watcher_loop(stop_event)` | private `watch_loop`, public `ConfigManager::poll_config_file` | `poll_config_file` is one look. It returns `true` when it read the file again. The look runs on `spawn_blocking`, so the callbacks do not block the runtime. |
| `register_config_change_callback` | `ConfigManager::register_config_change_callback(ConfigCallback)` | A callback is an `Arc<dyn Fn() + Send + Sync>`. The same `Arc` is held once. |
| `unregister_config_change_callback` | `ConfigManager::unregister_config_change_callback(&ConfigCallback)` | Matches with `Arc::ptr_eq`. |
| `_trigger_config_change_callbacks` | `ConfigManager::trigger_config_change_callbacks` | A callback that panics is caught and logged. The others still run. |
| `is_file_watcher_running` | `ConfigManager::is_file_watcher_running()` | A method, where Python has a property. |
| `_file_watcher_stop_event`, `_file_watcher_thread` (attributes) | private `WatcherState` | |

## `config_modules/io_operations.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `IOOperationsMixin` | `manager_io.rs`, `impl ConfigManager` | |
| `export_config(include_network_security)` | `ConfigManager::export_config` | `exported_at` is UTC. Python used the local time. |
| `import_config(config_data, merge, save)` | `ConfigManager::import_config(&Value, merge, save) -> bool` | |
| `_deep_merge` | crate private `manager_io::deep_merge` | |
| `backup_config(backup_path)` | `ConfigManager::backup_config(Option<&Path>) -> Result<PathBuf, ConfigError>` | |
| `restore_config(backup_path)` | `ConfigManager::restore_config(&Path) -> bool` | The file is written fresh, so its comments are gone. Callbacks run. |

## `config_modules/toml_engine.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | |
| `is_config_content_error` | `toml_engine::is_config_content_error(&ConfigError)` | True for `Content` and `Validation`. |
| `_TABLE_LIKE` | dropped | It names two tomlkit classes. `toml_edit` has one table type, and the same code path handles a table that is split in the file. |
| `_new_key_index`, `_add_toml_key` | private `Edit::add`, `Edit::add_value` | A new key goes below the last key of its table, above the banner of the next table. |
| `_same_toml_data` | `toml_engine::same_toml_data` | |
| `_identical_toml_data` | `toml_engine::identical_toml_data` | |
| `_file_already_says` | private `toml_engine::file_already_says` | |
| `_contains_toml_data` | `toml_engine::contains_toml_data` | |
| `_merged_toml_data` | `toml_engine::merged_toml_data` | |
| `TomlEngineMixin` | `toml_engine` functions | There is no mixin. The functions take the original text. |
| `_parse_toml` | `toml_engine::parse_toml` | |
| `_parse_toml_document` | private `toml_engine::parse_document` | |
| `_save_toml_with_comments` | `toml_engine::save_toml_with_comments(original, &Map)` | See "TOML layout". |
| `_toml_as_intended` | `toml_engine::toml_as_intended` | |
| `_update_toml_table` | private `Edit::update_table` | |
| `_save_network_security_toml` | `toml_engine::save_network_security_toml(original, &Map)` | |
| `tomlkit.dumps(tomlkit.item(...))` | `toml_engine::dump_toml` | The fresh writer. |
| (the template overlay in `_migrate_jsonc_to_toml`) | `toml_engine::overlay_on_template` | |

## `config_modules/network_security.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | |
| `_clean_api_token` | `netsec::clean_api_token` | |
| `_clean_token_rotated_at` | `netsec::clean_token_rotated_at` | Uses `isofmt::fromisoformat_is_valid` for `datetime.fromisoformat`. |
| `NetworkSecurityMixin` | `manager_netsec.rs`, `impl ConfigManager` | |
| `_validate_network_security_config` | `netsec::validate_network_security` | |
| `_atomic_write_config` | crate private `Shared::atomic_write_config` | |
| `_save_network_security_config_immediate` | private `Shared::save_network_security_immediate` | |
| `set_network_security_config` | `ConfigManager::set_network_security_config(&Value, save, trigger_callbacks)` | |
| `update_network_security_config` | `ConfigManager::update_network_security_config(&Map, save, trigger_callbacks)` | `enable_access_control` is read as `access_control_enabled`. Other unknown keys are ignored. |
| `get_network_security_config` | `ConfigManager::get_network_security_config` | The 30 second copy stays. |
| `_network_security_when_unreadable` | `netsec::network_security_when_unreadable`, private `Shared::network_security_when_unreadable` | The last good section, or loopback only. |

## `config_utils.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | |
| `Number`, `T` | dropped | Typing aliases. |
| `clamp_value` | `utils::clamp_value<T>` | A NaN passes through. |
| `clamp_dataclass_field` | dropped | No caller in `src/`. Only `tests/test_config_utils.py` uses it. It reads a Python dataclass. |
| `get_compat_config` | `utils::get_compat_config` | |
| `LEGACY_KEY_ALIASES` | `utils::LEGACY_KEY_ALIASES` | |
| `apply_legacy_key_aliases` | `utils::apply_legacy_key_aliases` | |
| `get_typed_config` | dropped | No caller in `src/`. The typed form is `sections::typed_config` and `ConfigHandle::snapshot()`. |
| `validate_enum_value` | `utils::validate_enum_value` | |
| `truncate_string` | `utils::truncate_string` | Counts characters. |
| `OWNER_ONLY_FILE_MODE` | `files::OWNER_ONLY_FILE_MODE` | |
| `restrict_to_owner` | `files::restrict_to_owner` | |
| `_restrict_descriptor_to_owner` | private `files::restrict_descriptor_to_owner` | |
| `write_text_owner_only` | `files::write_text_owner_only(path, text, tighten_existing)` | |
| `_IS_WINDOWS`, `_windows_file_busy`, `_WINDOWS_FILE_BUSY_ERRORS` | `cfg!(windows)`, private `files::windows_file_busy` | |
| `_REPLACE_RETRY_DELAYS` | private `files::REPLACE_RETRY_DELAYS_SECONDS` | |
| `atomic_write_text` | `files::atomic_write_text(path, text, AtomicWrite)` | |

## `shared_types.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `_coerce_bool` | `coerce::coerce_bool` | `coerce::lax_bool` and `coerce::safe_bool` are what Pydantic does after it. |
| `_coerce_int`, `SafeInt` | dropped | No field uses `SafeInt`. The integer fields use `_clamp_int`. |
| `_clamp_int` | `coerce::clamp_int` | |
| `_clamp_int_allow_zero` | `coerce::clamp_int_allow_zero` | |
| `_clamp_float` | `coerce::clamp_float` | |
| `_coerce_float`, `SafeFloat` | dropped | No field uses `SafeFloat`. |
| `_coerce_str` | `coerce::coerce_str` | `coerce::safe_str` is the `SafeStr` check after it. |
| `SafeBool`, `SafeStr` | `coerce::safe_bool`, `coerce::safe_str` | |
| `NotificationSectionConfig` | `model::NotificationConfig` | Rules in the private table `sections::NOTIFICATION`. |
| `WebUISectionConfig` | `model::WebUiConfig` | `sections::WEB_UI`. |
| `MdnsSectionConfig` | `model::MdnsConfig` | `enabled` is `model::BoolOrText`. |
| `NetworkSecuritySectionConfig` | `model::NetworkSecurityConfig` | |
| `FeedbackSectionConfig` | `model::FeedbackConfig` | |
| `SECTION_MODELS` | `sections::SECTION_NAMES`, private field tables in `sections.rs` | `sections::section_defaults(name)` is `model().model_dump()`. |
| `NotificationConfig`, `MdnsConfig`, `NetworkSecurityConfig`, `FeedbackConfig` (aliases) | `config::NotificationConfig`, `MdnsConfig`, `NetworkSecurityConfig`, `FeedbackConfig` | The Rust section types carry these names. |
| `FeedbackImage`, `FeedbackResult` (re-exports) | `aiia_types::{FeedbackImage, FeedbackResult}` | Defined in `aiia-types`. The re-export is dropped. |

The sections keep keys that they do not know in `extra`, as `extra="allow"` did.

## `web_ui_validators.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | |
| `VALID_BIND_INTERFACES`, `DEFAULT_BIND_INTERFACE`, `LOOPBACK_ALLOWED_NETWORKS`, `DEFAULT_ALLOWED_NETWORKS`, `DEFAULT_TRUSTED_PROXY_HOPS`, `MAX_TRUSTED_PROXY_HOPS` | `network::` constants of the same names | |
| `validate_auto_resubmit_timeout` | `network::validate_auto_resubmit_timeout` | |
| `parse_bind_interface`, `validate_bind_interface` | `network::parse_bind_interface`, `network::validate_bind_interface` | |
| `validate_network_cidr` | `network::validate_network_cidr` | |
| `_normalize_ip_str`, `_canonical_ip_entry`, `_judge_ip_entry` | private functions of the same names in `network.rs` | |
| `normalize_ip_entries` | `network::normalize_ip_entries` | |
| `unusable_ip_entries` | `network::unusable_ip_entries` | |
| `validate_allowed_networks` | `network::validate_allowed_networks` | |
| `validate_blocked_ips`, `blocked_ips_problem` | `network::validate_blocked_ips`, `network::blocked_ips_problem` | |
| `validate_trusted_hosts`, `validate_trusted_proxy_hops` | `network::validate_trusted_hosts`, `network::validate_trusted_proxy_hops` | |
| `validate_network_security_config` | `network::validate_network_security_config` | |
| `ipaddress.ip_address`, `ipaddress.ip_network` | `ip::parse_address`, `ip::parse_network` | Follow CPython 3.13 step by step. The standard library parser of Rust accepts other text. |

## `dir_settings.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `AUTO_TOKEN`, `MAX_CONFIGURED_DIRS`, `MAX_PATH_LENGTH` | `dirs::` constants of the same names | |
| `normalize_dir_list` | `dirs::normalize_dir_list` | |
| `safe_home`, `safe_cwd`, `expand_user` | `dirs::safe_home`, `dirs::safe_cwd`, `dirs::expand_user` | |
| `local_images.normalize_image_dirs`, `DEFAULT_IMAGE_DIRS` | `dirs::normalize_image_dirs`, `dirs::DEFAULT_IMAGE_DIRS` | Named by `shared_types.py`. |
| `skill_catalog.normalize_skill_dirs`, `DEFAULT_SKILL_DIRS` | `dirs::normalize_skill_dirs`, `dirs::DEFAULT_SKILL_DIRS` | Named by `shared_types.py`. |

## `prompt_switching.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `RESUBMIT_MODE_ESCALATE`, `RESUBMIT_MODE_ROTATE`, `RESUBMIT_MODES`, `RESUBMIT_MODE_DEFAULT`, `RESUBMIT_FOLLOWUPS_MAX`, `SUFFIX_PRESETS_MAX`, `PROMPT_TEXT_MAX_LENGTH`, `SUFFIX_PRESET_KEYS` | `prompt_switching::` constants of the same names | |
| `normalize_resubmit_mode` | `prompt_switching::normalize_resubmit_mode` | |
| `normalize_resubmit_followups` | `prompt_switching::normalize_resubmit_followups` | |
| `_condition` | private `prompt_switching::condition` | |
| `normalize_suffix_presets` | `prompt_switching::normalize_suffix_presets` | Uses `casefold::casefold` for `str.casefold()`. |
| `_readable_followups`, `_readable_mode`, `_readable_presets`, `_READERS` | private functions in `prompt_switching.rs` | The table is a match inside `unusable_fields`. |
| `unusable_fields` | `prompt_switching::unusable_fields` | |
| `pick_resubmit_prompt`, `pick_prompt_suffix` | `prompt_switching::pick_resubmit_prompt`, `prompt_switching::pick_prompt_suffix` | |
| `_match_key` | private `prompt_switching::match_key` | |
| `text[:limit]` | `prompt_switching::head` | Public, because the MCP code cuts prompts, options and messages the same way. |

## `exceptions.py`

The brief takes the config errors only. The other classes are used by `web_ui.py` and `server_feedback.py`, which belong to other slices.

| Python | Rust | Notes |
| --- | --- | --- |
| `AIAgentError` | dropped | `ConfigError` has no `code` and no `details`. The config code never sets them. |
| `ConfigError` | `error::ConfigError` | An enum built with `thiserror`. It also covers the failures that Python raised as `OSError`, `ValueError` or `TypeError`. |
| `ConfigFileNotFoundError` | `ConfigError::FileNotFound` | Python never raises it, and nothing builds the variant. A caller may match it. |
| `ConfigValidationError` | `ConfigError::Validation` | |
| `ServiceConnectionError` and its children, `TaskError` and its children, `NotificationError`, `ValidationError`, `make_error_response` | not in this slice | |

## `config_modules/__init__.py`

`__all__` lists the four mixins. Dropped: Rust has no mixins. The methods are `impl ConfigManager` blocks in `manager.rs`, `manager_io.rs`, `manager_netsec.rs` and `watcher.rs`.

## Rust names that Python does not have

| Rust | What it is |
| --- | --- |
| `ConfigHandle`, `ConfigChange` | The live config as typed `Config`. `new`, `with_manager`, `open`, `manager`, `snapshot`, `path`, `subscribe`, `replace`, `reload`, `update(section, changes) -> (Arc<Config>, Vec<String>)`, `on_disk_config_invalid`. `update` refuses a section that is not one of the five with `ConfigError::Validation`. The changed keys are `section.key`, in the order of the sections. |
| `timers::{Timers, TimerHandle, ThreadTimers, ManualTimers, Job}` | `threading.Timer` of the delayed save, with a manual twin for tests. |
| `watcher::{Pace, RuntimePace, DEFAULT_INTERVAL}` | The wait of the watcher. |
| `env::{Env, ProcessEnv, MapEnv}` | The environment as a trait. A function from a name to an optional value is an `Env` too. |
| `paths::{PathContext, Platform, PathError}` and `home_dir`, `user_home_of`, `user_config_dir`, `normalize_path`, `join_path`, `path_exists`, `path_is_dir` | `platformdirs`, `Path.home()`, `pathlib` spelling and the inputs that `sys`, `os` and `platform` gave. |
| `files::{read_text_utf8_sig, decode_utf8_sig, universal_newlines, ReadError}` | `read_text(encoding="utf-8-sig")` and its newline rule. |
| `pyint::parse_int`, `pyjson::{dumps, dumps_indented, dumps_indent2, py_equal}`, `pyrepr::{py_str, py_repr, py_truthy, py_type_name, repr_text, is_printable}`, `casefold::casefold`, `isofmt::fromisoformat_is_valid` | Python value rules that `serde_json` and the standard library do otherwise. `pyjson` takes `ensure_ascii` and `indent`. `is_printable` reads `printable_table.rs`, a table of the oracle (Unicode 15.1), and not the Unicode data of the standard library. The MCP code calls all of these. |
| `timefmt::{compact_utc, export_stamp}` | `time.strftime`, in UTC. |
| `redact::{is_sensitive_key, redact_sensitive, SENSITIVE_KEY_SUBSTRINGS, REDACTED_VALUE}` | The `--print-config` rule of `server.py`. |
| `env::{ENV_WEB_UI_HOST, ENV_WEB_UI_PORT, ENV_WEB_UI_LANGUAGE, coerce_env_str, coerce_env_int, active_web_ui_overrides}` | The helpers of `service_manager.py` for the three Web UI variables. See "Environment variables". `coerce_env_int` logs the warnings of `_coerce_env_int` with their Python text. The MCP settings and `--print-config` call these helpers. |

## Environment variables

The config code reads the variables below. Each has a twin in `paths.rs`, which reads them through the `Env` trait.

| Variable | Python reads it in | Rust |
| --- | --- | --- |
| `AI_INTERVENTION_AGENT_CONFIG_FILE` | `find_config_file` | `env::ENV_CONFIG_FILE`, read by `paths::find_config_file` |
| `AI_INTERVENTION_AGENT_DEV_MODE`, `AI_INTERVENTION_AGENT_USER_MODE` | `_is_uvx_mode` | `paths::is_user_mode`. True for `1`, `true`, `yes`, `on`, `enabled` in any case. |
| `UVX_PROJECT` | `_is_uvx_mode` | `paths::is_user_mode`. Any value that is not empty. |
| `UV_TOOL_DIR`, `UV_CACHE_DIR`, `UV_PYTHON_INSTALL_DIR`, `PIPX_HOME`, `PIPX_LOCAL_VENVS` | `_is_isolated_install_runtime` | private `paths::is_isolated_install_runtime` |
| `XDG_CONFIG_HOME` | `platformdirs`, `_resolve_standard_user_config_dir`, `_get_user_config_dir_fallback` | `paths::user_config_dir`, `resolve_standard_user_config_dir`, `fallback_user_config_dir` |
| `APPDATA` | `_get_user_config_dir_fallback` on Windows | `paths::fallback_user_config_dir` |
| `HOME`, `USERPROFILE`, `HOMEDRIVE`, `HOMEPATH`, `LOCALAPPDATA` | `Path.home()` and `platformdirs`, not by name | `paths::home_dir`, `paths::user_config_dir` |

`platform.system()`, `sys.executable`, `__file__` and `Path.cwd()` are not variables. Their twins are the fields of `PathContext`: `platform`, `exe` and `cwd`. The location of the module has no twin, because the program has no module file. The executable takes its place.

`AI_INTERVENTION_AGENT_WEB_UI_HOST`, `AI_INTERVENTION_AGENT_WEB_UI_PORT` and `AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE` are not read by the config code. `service_manager.py` reads them and lays them over the settings at start. `env::active_web_ui_overrides` holds that rule for the Web UI slice. The manager does not apply it, as Python's does not.

## The section cache

Dropped: the per-section cache with its 10 second TTL and its statistics. The grep of `src/ai_intervention_agent` found these users outside `config_manager.py` and the tests of the cache itself:

| Name | Users in `src/` | Decision |
| --- | --- | --- |
| `cache_epoch` | `notification_manager.py` (compares it to know that the config was replaced) | Kept. |
| `invalidate_all_caches` | `network_security.py`, `io_operations.py` (they call it after a write), `web_ui_routes/system.py` (a docstring) | Kept as a private step. It drops the `network_security` copy and moves the epoch. |
| `invalidate_section_cache`, `get_cache_stats`, `reset_cache_stats`, `set_cache_ttl`, `get_section(use_cache=...)` | none | Dropped. |

No route reports the numbers. A section is validated on every `get_section`. The work is a few microseconds.

The 30 second copy of `network_security` stays. It is the read path of that section, not a cache of a validation.

## Behavior worth knowing

- A change is written 3 seconds after it. A newer change takes the place of the waiting one, and one write follows. `set(key, value, false)` stays in memory. `force_save` writes at once and ends the wait.
- A save writes nothing when the text is the same as the text this process last read or wrote. It also writes nothing when the file on disk differs from that text. Then the file is read again and the unsaved changes of this process are lost. Python does the same.
- A file that cannot be parsed sets `on_disk_config_invalid`. Reads give the defaults, or the last good config. Nothing is written over the file, also at `shutdown`. When the file is fixed, the watcher or `reload()` clears the flag. No `.corrupt` copy is made. Python makes none.
- `network_security` is not in memory. A read goes to the file, with a copy that lives 30 seconds. A file that cannot be read gives the last good section, or loopback only, never a wider one. A write of the section is at once, with no pause.
- `reload()` replaces memory with the file, drops keys that waited for a write (the warning names them), cancels the waiting save and adds one to `cache_epoch`. It does not run the callbacks. The watcher and `restore_config` do.
- A key set with `save` waits in `pending`. At the write it is set again. A key that was changed in between through `update_section` goes back to the old value. Python does the same.
- `import_config` with `save` keeps the imported top-level keys as whole sections in `pending`. A merged section loses the keys that the import did not name, until the next load. Python does the same.
- A value that equals the one in memory by Python `==` changes nothing: `1`, `1.0` and `true` are the same value. No write and no callback follow.
- The Web UI environment overrides are not applied by the manager. See "Environment variables".
- A TOML float that is `inf`, `-inf` or `nan` is the text `"inf"`, `"-inf"` or `"nan"` in memory, because `serde_json::Value` holds no such number. `get_float` reads the text as `float()` does. `get_int` gives the default. Python raises `OverflowError` out of `get_int` for `inf`, and gives the default for `nan`. A TOML date is its text. An integer beyond 64 bits makes the file unreadable.
- Two time stamps are UTC: the `.migrated-<stamp>` name of a retired left-over config and `exported_at`. Python used the local time. The crate has no time zone data, and both are labels that nothing reads back.
- A section that is not a table is read as an empty one, so every key has its default. A key that a rule cannot read takes its default, and the others keep their values.
- Python writes a wrong file in one recorded save. After a `[network_security."y z"]` table, tomlkit puts the dotted key `network_security.blocked_ips` under that table. The recorder marks the case. The Rust save must mean what was asked, and the test checks that.

## TOML layout

The save keeps the comments and the layout of the file. `toml_edit` does what tomlkit does for the shipped template and for files of its shape. After each edit the text is read back. When it does not mean what was asked, the whole file is written fresh, as Python does. The tests treat these checks as hard failures: the data must be equal, and every comment of the Python text must be in the Rust text.

Two tomlkit rules are copied, because they decide where blank lines and comments go:

- Replacing an array of tables drops the blank lines and comments between its last table and the next header. In tomlkit they belong to the body of the last table.
- Comments before a plain key are separate items. They stay where they are when a table replaces the key.

Of 1,584 recorded saves, 1,474 are byte for byte the same as tomlkit. In 110 the bytes differ and the file means the same. In the 427 saves of the `network_security` table the numbers are 404 and 22, and one is the Python flaw above. The known counts are `SAVE_LAYOUT_DIFFERENCES = 110` and `NETWORK_SAVE_LAYOUT_DIFFERENCES = 22` in `tests/vectors_config_toml.rs`. A change of either number needs a reason in `decisions/config.tsv`.

All 110 start from a hand-written file of an unusual shape:

| Cause | Saves | What differs |
| --- | --- | --- |
| CRLF line ends | 15 | tomlkit keeps `\r\n`. `toml_edit` gives `\n`. The manager reads a file with universal newlines, as Python does, so it never passes a CR to the engine. |
| Dotted keys (`notification.enabled = true`) | 48 | The place of a key that is added next to dotted keys. tomlkit puts it between them, `toml_edit` after the last one. |
| Inline tables (`notification = {enabled = true}`) | 15 | The inline table becomes a `[table]`. tomlkit keeps it in its place. `toml_edit` writes it after the other tables. |
| A table or an array of tables replaced by a plain value (22), or a value by a table (2), with comment banners, an indented table or a parent without a header near it | 24 | Where the blank lines and the comments around the changed key end up. |
| Tables out of order (`[a]`, `[b]`, `[a.sub]`) and headers with spaces inside the brackets (`[ a .c]`) | 8 | A blank line that tomlkit adds or leaves out, and the spaces in a header that tomlkit keeps. |

The 22 saves of the `network_security` table have the same causes.

The manager replay has ten scenarios that may differ in the bytes of the file and never in what it says: `sections_set_notification_wrong`, `sections_update_notification_wrong`, `sections_update_section_notification_wrong`, `sections_set_web_ui_wrong`, `sections_update_web_ui_wrong`, `sections_update_section_web_ui_wrong`, `sections_update_feedback_wrong`, `sections_update_section_feedback_wrong`, `io_import_scalar_over_table` and `random_011`. Each starts from a section written as a plain value, and the save puts a table in its place. tomlkit puts that table in front of the first table at or after the old slot (`_replace_at`), so a second one goes in front of the first. `toml_edit` has no such insert. For these the recorded hash of the parsed file and the hash of the sorted config in memory must match. The list is `LAYOUT_ONLY` in `tests/vectors_config_manager.rs`. An entry that no longer differs fails the test.

## Tests and vectors

The behavior in this map is replayed against vectors that the Python code wrote. Re-record one with `PYTHONPATH=src "$AIIA_ORACLE_PYTHON" tools/golden/vectors/<name>.py`. The output is the same bytes on every run.

| Vector file | Recorder | Replay | What it holds |
| --- | --- | --- | --- |
| `config_misc.json.gz` | `config_misc.py` | `tests/vectors_config_misc.rs` | `config_utils.py`, redaction, the env helpers, `int()` of text (832), `casefold` (1,474), UTC stamps |
| `config_netsec.json.gz` | `config_netsec.py` | `tests/vectors_config_netsec.rs` | the section as the manager validates it (606), the manager read of the section (606), the token cleaners, `fromisoformat` (7,404) |
| `config_network.json.gz` | `config_network.py` | `tests/vectors_config_network.rs` | `web_ui_validators.py`: IP and network parsing (3,574), the validators, the constants |
| `config_paths.json.gz` | `config_paths.py` | `tests/vectors_config_paths.rs` | directories (188), user mode (1,016), `find_config_file` (886), on temp trees with a pretended platform |
| `config_prompts.json.gz` | `config_prompts.py` | `tests/vectors_config_prompts.rs` | `prompt_switching.py` and `dir_settings.py` |
| `config_sections.json.gz` | `config_sections.py` | `tests/vectors_config_sections.rs` | the defaults, every field rule, whole sections (1,055) |
| `config_toml.json.gz` | `config_toml.py` | `tests/vectors_config_toml.rs` | parse (102), fresh dump (1,021), save (1,584), `network_security` save (427), the check of written text (521), the comparators (6,000) |
| `config_manager.json.gz` | `config_manager.py` | `tests/vectors_config_manager.rs` | 476 scenarios of the manager on temp files, from 33 starting files, about 70,000 recorded values |

Tests that a recording cannot hold:

- `tests/config_watcher.rs` (11 tests): the watcher on a gated pace. An edit is noticed at the next look and the callbacks run once. Two edits in one interval are one change. A write by the manager is not read again. A file that is gone is no change. Stop is final. Starting twice makes one task. A start reads a file that changed while the watcher was off. A callback that panics does not stop it. One test runs the real pace on the paused clock of tokio.
- `tests/config_manager_pause.rs` (4 tests): the 3 second wait before a save, the restart of the wait by a second change, no wait without `save`, and `force_save`.
- `tests/config_handle.rs` (13 tests): the handle with and without a file, the validated `update` with its changed keys, clamping, an unknown section, one message per change for each subscriber, a snapshot that does not change, `reload`, and the handle after the manager is dropped.

Mutation checks that fail a test on purpose: a pause of 2 seconds, a timer that is not cancelled, a file that changed on disk and is not noticed at a save, a file that cannot be parsed and is overwritten, a watcher that does not read at its start, a stop that does not abort the task, a watcher that does not tell the callbacks, and a watcher that reloads on an unchanged modification time.
