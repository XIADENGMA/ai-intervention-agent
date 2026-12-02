# Brief W22: wire the MCP process to the real config

Slice name: `mcp-wire`. Branch: `rust-rewrite-mcp-wire`. Read `worker-guide.md` first.

## Goal

The MCP process and `--print-config` still read the configuration through a stand-in, `crates/ai-intervention-agent/src/mcp/config_file.rs`. The `config` slice is merged now. Replace the stand-in with the real thing, then remove the copies of Python helpers that the `mcp` and `config` slices both wrote. When you finish, the process reads, merges, validates, migrates and watches the config file exactly as the Python process does.

## Python to read

- `src/ai_intervention_agent/config_manager.py`: `get_config()` (global manager, the watcher starts on the first call, the `atexit` hook) and the comment near line 420 about a broken config file.
- `src/ai_intervention_agent/server.py:926-1000` (`_print_effective_config`) and every call of `get_config()` or `config_manager` in `server.py`, `server_feedback.py`, `server_config.py`, `service_manager.py` and `web_ui_validators.py`.
- `docs/rust-rewrite/api/config.md`: the Rust twin of each name, the handle, the watcher and the layout rules.
- `docs/rust-rewrite/api/mcp.md` and `docs/rust-rewrite/decisions/mcp.tsv`, `decisions/mcp-finish.tsv`: what the `mcp` slice assumed about the stand-in.

## What to do

1. **Real loader.** `run_stdio` opens `ConfigHandle::open("config.toml")` (check which name Python's `ConfigManager()` uses), starts the file watcher on the runtime (`handle.manager()` then `start_file_watcher`), and calls `shutdown()` on every way out of the process (end of input, signal, error). `--print-config` opens the manager the same way, without the watcher. Opening a manager has side effects in Python: it creates the default file when none exists and it migrates a legacy file. The Rust manager does both. Make sure `--print-config` and the server trigger them at the same moments as Python.
2. **Print the merged config as Python does.** Python prints `get_config().get_all()` for the sections and `cfg.config_file` for the path. Use `ConfigManager::get_all()` and `ConfigManager::config_file()`. Delete `read_raw`, `locate`, `ConfigFile` and the private `merge` of `print_config.rs` when nothing needs them. The two scenarios `mcp_cli_print_config` and `mcp_cli_print_config_secrets` must pass unchanged. Add scenarios under `contract/mcp/` named `mcp_cli_print_config_<case>` for: a missing file (the file gets created, and the output is the same as Python's), a legacy JSONC file next to a missing TOML file, a file that is not valid TOML, a file with unknown sections and unknown keys, a file with a wrong type in `web_ui.port`, each of the three `AI_INTERVENTION_AGENT_WEB_UI_*` overrides, and `AI_INTERVENTION_AGENT_CONFIG_FILE` pointing to a directory. Record each against Python with `cargo xtask contract record`. A scenario that cannot match Python goes into `contract/pending.txt` with a reason.
3. **The trait.** `ConfigSource` has one real implementor after step 1. If nothing else implements it, replace `Arc<dyn ConfigSource>` by `Arc<ConfigHandle>` everywhere (server, server_info, webui, feedback, print_config, tests) and delete the trait. If a test needs a second source, say why in the decisions file.
4. **Copies.** The `mcp` slice wrote its own `mcp/prompts.rs` (port of `prompt_switching.py`), `mcp/casefold.rs` with `casefold_table.rs`, `mcp/pyjson.rs`, the Web UI override helpers in `mcp/settings.rs`, and the `charclass`/`printable` tables. The `config` slice wrote `config/prompt_switching.rs`, `config/casefold.rs`, `config/pyjson.rs`, `config/env.rs`. For each pair compare behavior with the vectors. Keep one copy, put it where both sides can reach it, and point the other users at it. Keep every vector test green. If a pair differs in behavior, Python decides: read the Python function, add a vector case that shows the difference, and fix the copy that is wrong. A pair that you cannot merge safely stays as it is, with a reason in the decisions file.
5. **`main.rs`.** Change `run_print_config` and `run_mcp` to use the real loader. Do not touch `run_web` except for imports that break. The `service-web` slice rewrites it later.

## Rules for this slice

- Do not edit anything under `crates/ai-intervention-agent/src/web/` except `web/settings.rs` if the compiler forces an import change. Other workers port the routes there at the same time.
- Do not edit the config behavior itself (`src/config/`). If you find a bug there, write it under Open questions, and add a failing test only if it is marked `#[ignore = "<reason>"]`. The lead decides.
- Every scenario you add must pass against the Rust binary (`cargo xtask contract verify`) and be recorded from Python (`cargo xtask contract record`).

## Tests you must write

1. Scenarios named above.
2. A unit test that starts the loader on a temp file, edits the file and sees the new value through the handle (use the manual pace of the config slice, no real sleeps).
3. A test that `run_stdio` stops the watcher and writes a pending change when input ends. Use the existing MCP test client under `crates/ai-intervention-agent/tests/`.
4. For each merged pair of copies, one mutation check that makes a vector fail.

## Hand back

`docs/rust-rewrite/api/mcp.md` updated (the stand-in is gone, name the new paths), `decisions/mcp-wire.tsv`, and the final report.
