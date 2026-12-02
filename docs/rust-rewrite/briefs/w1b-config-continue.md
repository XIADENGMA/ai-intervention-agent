# Brief W1b: config, continuation

Slice name: `config`. Branch: `rust-rewrite-config` (already checked out in your worktree).

A previous worker took this slice and hit its 240 minute limit. It committed some of the work and left the rest in four uncommitted files, which the lead committed. You continue from the branch. Read `docs/rust-rewrite/briefs/w1-config.md` first. It is still the full brief. This file says what is done, what is left, and how to work so that nothing is lost again.

## How to work (read this twice)

- Commit after every module or every group of functions you finish. Never go more than 30 minutes without a commit. A worker that is killed at the time limit loses what is not committed.
- Work in this order: first the missing functionality, then the tests that prove it, then the polish. The previous worker spent hours on mutation checks and layout details of one module and never reached the manager. Do not repeat that.
- Time-box the TOML layout work (below) to 45 minutes.
- You have 360 minutes. The machine is busy, so a full `cargo test --workspace` can take several minutes. Run only the tests of your slice while you work, and the whole workspace before each larger commit.

## What exists on the branch

Read `git log` and `crates/ai-intervention-agent/src/config/`. In short, these are ported with vectors recorded from Python:

- `coerce.rs`, `pyint.rs`, `pyrepr.rs`, `casefold.rs`, `isofmt.rs`, `timefmt.rs`, `utils.rs`: Python value rules (`config_utils.py` and helpers).
- `redact.rs`: secret redaction for `--print-config`.
- `ip.rs`, `network.rs`, `netsec.rs`: IP and CIDR parsing, `web_ui_validators.py`, the network-security rules.
- `paths.rs`: where the config file lives, the environment overrides, legacy migration helpers.
- `dirs.rs`, `prompt_switching.rs`, `sections.rs`, `env.rs`, `error.rs`, `model.rs`: directory lists, prompt-switching settings, the section models and their validators, errors.
- `toml_engine.rs`: reading and writing the TOML file with `toml_edit`, comments kept (a port of `config_modules/toml_engine.py`).

One test fails: `tests/vectors_config_toml.rs`, `save_keeps_comments_like_python`. It says that 121 of 1,479 saves are laid out differently from tomlkit, while the known count is 119. The semantic result is the same in every case. Only the place of an added key, or of the comment lines that belong to it, differs. See "The failing layout test" below.

## What is left

1. `ConfigManager`: port `config_manager.py` (`ConfigManager`, `get_config`, `find_config_file` is done in `paths.rs`). It needs these behaviors, checked against the Python code and its tests:
   - load: pick the file, create it from `config.toml.default` when missing, migrate legacy JSONC (`parse_jsonc`, `_migrate_jsonc_to_toml`) and the legacy macOS XDG file, quarantine or reset a corrupt file as Python does, merge with defaults, apply environment overrides, validate each section with the validators that exist.
   - `get`, `set`, `update`, `update_section`, `get_section`, `get_all`, `force_save`, `reload`, the delayed save with debounce (`_schedule_save`, `_delayed_save`), the change check (`_changed_on_disk_since_last_seen`), `on_disk_config_invalid`, the typed getters (`get_typed`, `get_int`, `get_float`, `get_bool`, `get_str`), `export_config`, `import_config`, `backup_config`, `restore_config`, `_deep_merge`.
   - Do not port internals that nothing observes: before you port the section cache, its TTL and its statistics (`get_cache_stats`, `reset_cache_stats`, `set_cache_ttl`, `cache_epoch`, `invalidate_*`), grep `src/ai_intervention_agent` and `tests` for each user. If only tests of the cache itself use it, drop it and say so in the API map. If a route reports the numbers, keep what the route needs.
2. `config_modules/file_watcher.py`: hot reload as a tokio task. Poll the modification time like Python (`start_file_watcher(interval=2.0)`), with the same debounce, callbacks (`register_config_change_callback`, `unregister_...`) and start and stop rules. Take a `Clock` so a test drives it.
3. `ConfigHandle`, the type the rest of the server uses (the first version is in `config/mod.rs`): `snapshot()`, a validated `update(section, changes) -> (new config, changed keys)`, `reload()`, `path()`, `subscribe()`. Build it on the manager. Keep `ConfigHandle::new(Config)` and `Default` working, because other slices construct it in tests.
4. `web_ui_validators.py`, `shared_types.py` and `config_utils.py`: check each function against the Rust code. Anything with no Rust twin is yours to port or to list as dropped (with the reason) in the API map.
5. The environment: which environment variables the Python code reads for config (`AI_INTERVENTION_AGENT_*`, `uvx` detection, and so on). Each one needs a Rust twin or an entry saying why not.
6. Hand-off files: `docs/rust-rewrite/api/config.md` (the map from every Python name in your files to its Rust path or "dropped" with a reason, like `docs/rust-rewrite/api/tasks.md`), `docs/rust-rewrite/decisions/config.tsv` (use `tools/decide.sh` with `AIIA_SLICE=config`), and the final report.

## Tests

- Vectors for the manager. Write a recorder under `tools/golden/vectors/` that runs the Python `ConfigManager` on temporary files for scripted scenarios and records the file text and the values after each step: load of a missing file, load of the default template, load of a file with unknown keys, load of corrupt content, `set` and `update` of every section with in-range, out-of-range and wrongly typed values, environment overrides, `update_section` with a rejected key, export, import, backup and restore. Replay the same scenarios in Rust on temporary directories and compare the file text and the values.
- A test of the file watcher on a fake clock (an edit is noticed within the interval, the callbacks fire once, stop is final).
- `cargo xtask contract` has no config route to test yet. The config routes are ported later on top of your API.
- The unit rules of the worker guide still hold: vectors must have a mutation check that fails when you break a rule.

## The failing layout test

You may spend 45 minutes on it. If the 121 cases do not drop to the known count with a general rule, do this and move on: keep the semantic checks (values equal, every comment kept) as hard failures, change the known count of byte-level layout differences to the current number, and write the reason in `decisions/config.tsv` ("tomlkit and toml_edit place a key that is added next to commented keys differently in N of 1,479 random saves; the saved file means the same and keeps every comment"). Say in the report which cases differ and why.

## Out of scope

The HTTP routes for config, the Web UI process, mDNS, logging setup, the access-list enforcement.
