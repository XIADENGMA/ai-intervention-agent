# system-host slice: API map

This page maps the host routes of `/api/system/*` in the Python server to their Rust port. They open the config file in an editor, say which address other devices should use, keep the iOS banner closed, and rotate and report the API token. Callers in other slices port from it.

- Python: `web_ui_routes/system.py` (the names listed below), the two functions `resolve_external_base_url` and `suggest_lan_base_url` of `server_config.py`, and `optional_json_object` of `web_ui_routes/_request_body.py`, which the web core owns.
- Rust: `ai_intervention_agent::web::system_host` in `crates/ai-intervention-agent/src/web/system_host/`, and the routes in `web/routes/system/{open_config,network_url,ios_a2hs,token}.rs`. `routes/system/mod.rs` has the module list and one router function, `host_router`. The slice `system-obs` adds its own `observability_router` to the same file.
- Out of scope: `sse_stats`, `system_health`, `system_metrics`, `system_log_level_*`, `recent_logs`, `system_notifications_test` and everything that renders Prometheus text. `system-obs` and `sse` own them.

## Wiring

```rust
use std::sync::Arc;
use ai_intervention_agent::config::paths::Platform;
use ai_intervention_agent::web::system_host::{HostServices, RecordingLauncher};

// The real server needs nothing. A route that finds no `HostServices` in the request uses
// `HostServices::system()`: the process environment, the real platform, `ProcessLauncher`,
// and the network cards of this computer.
let app = web::app(state);

// A test puts its own machine on the outside of the app.
let services = HostServices {
    env: Arc::new(env),                       // PATH, HOME, COMSPEC, AI_INTERVENTION_AGENT_OPEN_WITH
    platform: Platform::Linux,                // the rules for paths and for `which`
    sys_platform: "linux".to_owned(),         // `sys.platform`
    cwd: Some(work_dir),                      // where a relative path starts
    template: Arc::new(move || template.clone()), // find_default_config_template()
    launcher: Arc::new(RecordingLauncher::new()), // records the command, starts nothing
    network: Arc::new(network),               // the cards that the LAN suggestion reads
};
let app = web::app(state).layer(axum::Extension(services));
```

`routes::router()` merges `system::host_router()`. The six routes sit behind the whole pipeline: the access list, the token wall, the rate limits and the after-hooks apply to them as to every route.

## What changes for a caller

1. There is no `get_config()`. A route reads `state.config`, and the helpers take the section as a map. `config_view::section(&config, "web_ui")` and `config_view::network_security(&config)` give the maps, with the cleaning that the config layer does.
2. The editor is started through the trait `EditorLauncher`. `ProcessLauncher` is the real one and `RecordingLauncher` is the fake. No test starts a program.
3. A helper that touches the machine takes a `Machine` (the environment, the platform, `sys.platform` and the working directory). It never calls `set_current_dir`, so tests run in parallel.
4. Blocking work runs under `tokio::task::spawn_blocking`: the file checks, the config write and the network probe.
5. A path is text, not a `PathBuf`. Python builds `str(path)` for the answer and for the command, so the text is what must match.
6. `gate`, `token` and `base_url` are public for the slices that need them. `system-obs` can reuse `gate::is_authorized` and `token::safe_token_age_seconds`, which its health route and its log routes also need. `mcp` can reuse `base_url::resolve_external_base_url`.

## `system.py`, module level

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | Messages are English. |
| `get_config()` | `AppState.config: Arc<ConfigHandle>` | Dropped. It was a lazy import. |
| `_AUTO_DETECT_EDITORS` | `editor::AUTO_DETECT_EDITORS` | Ten names, in the order of Python. `--reuse-window` for `cursor`, `code`, `code-insiders` and `windsurf`. |
| `_ALLOWED_EDITOR_NAMES` | `editor::is_allowed_editor_name(&str)` | The ten names, `system` and `default`. |
| `_resolve_loopback_ips()` | private `gate::LOOPBACK_CLIENTS` | `127.0.0.1`, `::1`, `localhost`, `::ffff:127.0.0.1`. A plain set of texts, not the address rules of the token wall. |
| `_get_client_ip()` | `RequestFacts.client_ip` | The web core makes it. |
| `_visitor_is_hidden()` | `RequestFacts.visitor_is_hidden` | The web core makes it. |
| `_is_loopback_request()` | `gate::is_loopback_request(&RequestFacts)` | A hidden visitor is not on this computer. |
| `_get_configured_api_token()` | `guard::configured_api_token(&AppState)` | The web core. The config is read on every call, so a new token counts at once. |
| `_extract_request_api_token()` | `auth::extract_presented_token(authorization, x_api_token)` | The web core. |
| `_is_api_token_authorized()` | `gate::is_api_token_authorized(&AppState, &RequestFacts)` | No token configured means nothing matches. |
| `_is_authorized()` | `gate::is_authorized(&AppState, &RequestFacts)` | On this computer, or with the token. |
| `_resolve_allowed_paths()` | `allowed::resolve_allowed_paths(&Machine, Option<&Path>, Option<&Path>) -> Vec<String>` | The config file, then the template, each resolved, with no twin. A path that cannot be resolved is left out. |
| `_detect_default_editor()` | `editor::detect_default_editor(&Machine) -> (Option<String>, Vec<String>)` | The variable first, then the ten names. |
| `_system_open_command(target)` | `editor::system_open_command(&Machine, &str) -> Option<Vec<String>>` | `open`, the command interpreter, `xdg-open` or `gio open`, by `sys.platform`. |
| the choice inside `open_config_file` | `editor::plan_launch(&Machine, Option<&Value>, &str) -> Option<LaunchPlan>` | `LaunchPlan { command, editor }`. `None` is the 500 for no editor. |
| `os.environ["AI_INTERVENTION_AGENT_OPEN_WITH"]` | `editor::OPEN_WITH_VARIABLE` | |
| `subprocess.Popen(cmd, ...)` | `EditorLauncher::launch(&[String]) -> Result<(), LaunchError>` | `LaunchError::NotFound` is `FileNotFoundError`. `LaunchError::Failed` is any other `OSError`. |
| `Popen` of the real server | `ProcessLauncher` | Null streams, no shell, its own process group, and a thread that collects the exit status. |
| `shutil.which(cmd)` | `which::which(cmd, path, env, platform, cwd) -> Option<String>` | CPython 3.13 rules. |
| `os.path.split`, `ntpath.split` | `which::split(cmd, platform)` | Used to cut the name from the directory part. |
| `Path(text).expanduser()` | `pathlib::expanduser(text, env, platform)` | An unknown `~user` is an error, as in `pathlib`. `os.path.expanduser` would leave it. |
| `Path(text).resolve()` | `pathlib::resolve(text, cwd, platform)` | Not strict. A loop does not raise. |
| `Path(text).expanduser().resolve()` | `pathlib::expand_and_resolve(text, env, platform, cwd)` | The two calls that the route makes on a path of the body. |
| `Path(editor_path).name` | `pathlib::name(text, platform)` | |
| `candidate in allowed_paths` | `pathlib::same_path(left, right, platform)` | Case-insensitive on Windows. |
| `_compute_age_seconds_from_iso(value)` | `token::compute_age_seconds_from_iso(&Value, &PyDateTime) -> Option<i64>` | Whole seconds, cut toward zero. `None` for a future time. |
| `_safe_token_age_seconds()` | `token::safe_token_age_seconds(&Map, &PyDateTime) -> Option<i64>` | Takes the section that was read. `None` below 16 characters. |
| `secrets.token_urlsafe(32)` | `token::new_api_token()`, `token::token_urlsafe(&[u8])` | 32 bytes give 43 characters of `A-Z a-z 0-9 - _`. `API_TOKEN_BYTES` is 32. |
| `datetime.now(UTC).isoformat().replace("+00:00", "Z")` | `token::rotated_at_now(&dyn Clock)` | |
| `resolve_external_base_url(own, for_external_use)` | `base_url::resolve_external_base_url(Option<&OwnAddress>, &Sections, bool) -> String` | `OwnAddress` is the host, the port and the `external_base_url` of the Web UI. |
| `suggest_lan_base_url(port)` | `base_url::suggest_lan_base_url(i64, &Sections, &dyn NetworkProbe) -> Option<String>` | |
| `get_target_base_url(host, port)` | `mcp::urls::get_target_base_url` | The `mcp` slice ported it. `0.0.0.0` gives `localhost`. |
| `optional_json_object()` | `web::body::OptionalJsonObject` | The web core. A body that is missing, broken, not an object or not JSON is `{}`. |
| `SystemRoutesMixin._setup_system_routes` | `routes::system::host_router()` | The six routes of this slice. |
| `_PROM_*`, `_SSE_*_SPECS`, `_NOTIFICATION_*`, `_HOST_DETAIL_FIELDS`, `_HEALTH_*`, `_LAST_ERROR_*` | not here | `system-obs`. |
| `_safe_uptime_seconds`, `_safe_project_version`, `_safe_config_file_path`, `_safe_web_ui_env_overrides`, `_safe_build_info`, `_classify_last_error`, `_safe_per_provider_snapshot`, `_safe_notification_*` | not here | `system-obs`. |
| `_escape_prom_label_value` and the other `_format_prom_*` functions, `_iter_*_samples`, `_render_prometheus_metrics` | not here | `system-obs`. |
| `_get_mcp_tool_call_metrics_module` | not here | `system-obs`. |

## Routes

| Python view | Rust | Limit | Notes |
| --- | --- | --- | --- |
| `open_config_file` (`POST /api/system/open-config-file`) | `open_config::open_config_file` | 20 per minute | Visitor check, then the body, then the rules. A refused visitor uses the limit up too. |
| `open_config_file_info` (`GET /api/system/open-config-file/info`) | `open_config::open_config_file_info` | none | Exempt from every limit, the default one too. |
| `network_base_url_status` (`GET /api/system/network-base-url-status`) | `network_url::network_base_url_status` | 60 per minute | Any visitor that the access list lets in. |
| `ios_a2hs_dismiss` (`POST /api/system/ios-a2hs-dismiss`) | `ios_a2hs::ios_a2hs_dismiss` | 10 per minute | Any visitor. Never reads the body. |
| `rotate_api_token` (`POST /api/system/rotate-api-token`) | `token::rotate_api_token` | 5 per hour | Loopback only. A token does not help. |
| `api_token_info` (`GET /api/system/api-token-info`) | `token::api_token_info` | 30 per minute | Loopback only. A token does not help. |

### Answers

| Route | Status | Body |
| --- | --- | --- |
| open | 200 | `{"success": true, "path": <text>, "editor": <base name or "system">}` |
| open | 400 | `Server has no resolvable config file path.`, `` `path` must be a string when provided. ``, `Cannot resolve the provided path.`, `Config file does not exist: <path>` |
| open | 403 | `Only loopback callers or requests with a valid API token (Authorization: Bearer / X-API-Token) are allowed.`, `Provided path is not in the server-side allow-list of config files.` |
| open | 500 | `No editor found in PATH and no system default opener available.`, `Editor command vanished between detection and exec.`, `Failed to launch editor; check server logs for details.`, and Flask's 500 page for a file that cannot be examined |
| info | 200 | `{"success", "editor", "editor_available", "system_fallback_available", "allowed_paths", "primary_path"}` |
| info | 403 | `Only loopback callers or requests with a valid API token are allowed.` |
| status | 200 | `{"success", "effective_base_url", "is_loopback", "external_safe_base_url", "suggested_lan_base_url", "recommendation", "port"}`. `recommendation` is `ok`, `configure_external_base_url` or `bind_lan_interface`. |
| dismiss | 200, 500 | `{"success": true}`, or `Failed to persist dismiss state` |
| rotate | 200 | `{"success": true, "api_token", "token_length", "rotated_at"}` |
| rotate | 403 | `API token rotation requires loopback caller (127.0.0.1 / ::1). Token-based auth is deliberately rejected here to prevent token-rotation-hijacking attacks.` |
| rotate | 500 | `Failed to persist new token; old token remains active. Check disk space / file permissions / config.toml writability.` |
| token info | 200 | `{"success", "has_token", "token_length", "rotated_at", "age_seconds"}` |
| token info | 403 | `API token info endpoint requires loopback caller (127.0.0.1 / ::1). Token age is sensitive metadata.` |

## Names with no Rust counterpart

| Python | Why |
| --- | --- |
| the `except Exception` of `network_base_url_status` (500) | Every call in the probe has a fallback, and a Rust function cannot raise. |
| the `except Exception` of `api_token_info` (500) | The config read gives a map, not an exception. A token that is not text counts as no token. |
| `OSError` of `secrets.token_urlsafe` | Python has no `except` for it, so Flask answers its generic 500. Rust gives the same page when the system random source fails. |
| `start_new_session=True` | Rust offers `setsid` only through `unsafe`, which the workspace denies. `ProcessLauncher` uses `process_group(0)`. A Ctrl-C at the terminal of the server does not reach the editor in either case. |
| `close_fds=True` | The standard library closes what it opened with the close-on-exec flag. |
| the Swagger docstrings | The page `/apidocs` is a fixed fallback page that the `misc` slice serves. |

## Quirks kept from Python

1. `if requested_raw:` takes `""`, `0`, `null`, `false`, `[]` and `{}` as no path. Any other value that is not text is a 400.
2. `str(payload.get("editor") or "").strip().lower()` turns a number, a list or `true` into text that matches no editor. The name is then ignored and the search runs. A name outside the list is ignored too.
3. `system` and `default` skip the editors. A listed editor that is not on the `PATH` falls back to the search.
4. A body that is broken, not an object or not sent as JSON is `{}`, never a 400.
5. The visitor check comes first, so a refused visitor gets 403 even when the body declares more than the limit. An allowed visitor gets 413.
6. `Path.expanduser()` raises for a `~user` that has no home. The answer is 400 `Cannot resolve the provided path.`, not 403.
7. `Path.exists()` raises for a permission error on Python 3.13, the version of the oracle. Only a missing file, a part that is no directory, a bad descriptor and a link loop give no. The answer is Flask's generic 500 page, as in a locked directory.
8. A symlink loop does not raise in `resolve()`. The path is then not in the allow-list, so the answer is 403.
9. The age of a token is `int(total_seconds())`: 90.7 seconds is 90. A time less than a second ahead is age 0, and one second ahead or more is `null`.
10. The config layer clears a stamp that is not UTC or not valid ISO, and a stamp with no token. The info route then shows `""`.
11. A token counts from 16 characters. Below that `has_token` is false and `token_length` is `null`.
12. The stamp has a fraction only when it is not zero: `2023-11-14T22:13:20.500000Z`, but `2023-11-14T22:13:20Z`.
13. The status route uses the real port, not `web_ui.port`. With mDNS off, the listen address `0.0.0.0` gives `http://localhost:<port>`. With mDNS on for that address the answer is `http://<mDNS name>:<port>`.
14. The dismiss route writes the whole `web_ui` section back, so a key that the typed config does not know stays. It writes nothing when the flag is already true.
15. The editor is named by `Path(editor_path).name`. The system opener reports `system`.
16. `system_fallback_available` asks for the opener with the first allowed path, or with `.` when there is none.

## How each part is checked

| Part | Evidence |
| --- | --- |
| `which`, `split` | Vector `system_host_which`: 1440 POSIX cases, 2420 Windows cases and 382 `split` cases. The Windows rules run on a POSIX host with `shutil` told that the platform is `win32`. |
| `pathlib` calls | Vector `system_host_pathlib`: 206 `resolve`, 722 `expanduser` plus `resolve`, 346 `name` and 1352 `==` cases (the last under both flavours, so the case rule of Windows is pinned). |
| editor search, system opener | Vector `system_host_editor`: 589 editor cases and 2325 opener cases. |
| token helpers | Vector `system_host_token`: 22 generated tokens, 13 stamps, 345 ages and 20 section ages. |
| base URL | Vector `system_host_base_url`: 2200 `resolve_external_base_url` and 600 `suggest_lan_base_url` cases. |
| open and info routes, from request to command | Vector `system_host_open`: 1114 cases on the Flask test client, with a fake `Popen`. |
| status, dismiss, rotation, token info, the refusals and every limit through HTTP | 23 scenarios named `system_host_*`. Four of them need `service-web` and are in `pending.txt`. |
| the LAN suggestion of the status route | Scenario `system_host_network_status_lan`. A concrete IPv4 in `network_security.bind_interface` is used as it is, so the answer does not depend on the network cards. |
| the answer `bind_lan_interface` | No oracle check. It appears only when the machine has no usable address, so a recording would hold for one machine. `system_host_base_url` pins `suggest_lan_base_url` for the same cards, and `system_host_routes` checks the answer in-process with scripted cards. |
| 500 for a failed write of the token, in-process only | `system_host_routes`, `a_failed_write_keeps_the_old_token`. The scenarios cannot make a write fail. |
| 500 of the dismiss route | No test. The config manager defers the write, in Python too, so a full disk does not reach the route. The branch is for an `update` that fails. |
| Not verified against Python | The `ntpath` rules of `Path.resolve()`, `expanduser()` and `exists()` on a real Windows disk, the `~user` of a real account (the vectors use a user that does not exist), and `setsid` against `process_group(0)`. No Windows Python was at hand, and the other two belong to the host. |
| Not reachable through a scenario | The four scenarios that open a file need a config manager in the binary. Until `service-web` wires `LiveConfig` into the binary they are in `pending.txt`. They pass with a binary that opens `LiveConfig`. |
