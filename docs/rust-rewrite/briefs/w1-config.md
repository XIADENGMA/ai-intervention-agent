# Brief W1: config

Slice name: `config`. Branch: `rust-rewrite-config`.

## Goal

Port the whole configuration layer: the TOML file, its validation and defaults, environment overrides, hot reload, and the network-security settings. After your slice, the rest of the server reads settings through `config::ConfigHandle` and writes them through a validated update API. The behavior must match the Python code, including the odd cases: values that cannot be read fall back to a default, numbers are clamped, comments in the user's `config.toml` survive a save.

## Python files to port (read every one in full)

- `config_manager.py` (the manager: path resolution, load, save, sections, env overrides, defaults file)
- `config_modules/` (`toml_engine.py`, `io_operations.py`, `file_watcher.py`, `network_security.py`)
- `config_utils.py` (atomic write, clamp, truncate)
- `shared_types.py` (the pydantic section models and their validators: `SECTION_MODELS`)
- `web_ui_validators.py` (validators for bind interface, CIDR lists, trusted hosts, proxy hops)
- `dir_settings.py`
- `prompt_switching.py` (the prompt-switching settings that `shared_types.py` validates)
- The two functions that `shared_types.py` imports from other modules: `local_images.normalize_image_dirs` with `DEFAULT_IMAGE_DIRS`, and `skill_catalog.normalize_skill_dirs` with `DEFAULT_SKILL_DIRS`. Port only these two functions and constants, into `config/dirs.rs`. Other workers port the rest of those two files later and will import yours.
- `exceptions.py` (only the config errors: `ConfigError`, `ConfigFileNotFoundError`, `ConfigValidationError`)
- Also read `config.toml.default` and the tests under `tests/` that name these modules.

Already done, use them: `notify/bark_options.rs` (the Bark normalizers, call them from the notification section validators), `pycompat.rs` (Python white space, `float()`), `constants.rs` (the limits of `runtime_constants.py` and `task_constants.py`), `config/model.rs` (a first typed model that you may restructure freely, you own it).

## Rust module you own

`crates/ai-intervention-agent/src/config/` and `src/cli.rs` only for the `--print-config` flag handling that belongs to config (the printing itself, with secrets redacted, is in `server.py`: port the redaction rule into `config/redact.rs`, the MCP worker calls it).

## What others will call

- `ConfigHandle`: `snapshot() -> Arc<Config>`, a validated `update` that takes a section name and a map of changes and returns the new config plus the list of keys that changed, `reload()`, `path()`, and a way to subscribe to changes (a `tokio::sync::broadcast` or watch channel). Hot reload: a background task that notices a changed file within about 2 seconds, like `file_watcher.py`. Poll like Python does, or use a file watcher, but the delay and the debounce must match.
- Section accessors with typed structs: `notification`, `web_ui`, `network_security`, `feedback`, `mdns`, and whatever else `SECTION_MODELS` lists.
- The validators as plain functions on `serde_json::Value`, because REST routes pass loosely typed JSON. Port each coercion exactly: what a string, a float, a bool, a list does for each field. The notification worker and the config routes call them.
- Network settings helpers from `web_ui_validators.py` and `config_modules/network_security.py` (CIDR parse and normalize, `validate_*`). The web core worker uses these for the access list.
- Path rules: where `config.toml` lives on macOS, Linux and Windows. Python uses `platformdirs.user_config_dir`. Copy its rules per operating system by hand: the `directories` crate differs on Windows (Roaming vs Local). The environment variable `AI_INTERVENTION_AGENT_CONFIG_FILE` overrides the path. Read `config_manager.py` for every other override.

## Tests you must write

1. Vectors from `shared_types.py` and `web_ui_validators.py`: for every field of every section, a list of inputs of all JSON types (null, bool, int, float, numeric string, white-space string, list, object, huge and negative numbers) and what Python returned. Add structured generators for numbers and paths.
2. TOML engine vectors: input text (with comments, odd formatting, arrays, inline tables) plus a list of edits, and the exact text that `tomlkit` produced. Rust uses `toml_edit`. The saved file must match byte for byte where `tomlkit` and `toml_edit` can agree. Where they cannot, log the difference in your decisions and make the semantic result the same (same values, comments kept).
3. Load/save scenarios: missing file creates it from `config.toml.default`; corrupt file is quarantined or reset as Python does; read-only directory; unknown keys survive; env overrides.
4. A replay of the Python config tests that have exact expected values, as vectors.

## Out of scope

HTTP routes for config (`routes/system.py` and `routes/notification.py` are ported later), the Web UI process, mDNS (the `mdns` section model is yours, the service is not), logging setup, the access-list enforcement (web core worker).

## Coordination notes

The `NotificationConfig` struct exists twice in Python: as the `notification` section model in `shared_types.py` and as `NotificationConfig` in `notification_manager.py`. Port the section model once, here. The notification worker builds its manager on your type.
