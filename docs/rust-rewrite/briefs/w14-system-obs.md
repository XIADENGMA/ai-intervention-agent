# Brief W14: system routes, observability

Slice name: `system-obs`. Branch: `rust-rewrite-system-obs`. Read `routes-common.md` too.

## Goal

Port the routes that report on the running server: health, Prometheus metrics, log level, and recent logs.

## Routes and Python

`web_ui_routes/system.py` (read the whole file once; the other half goes to the `system-host` worker):

- `GET /api/system/health` (`:2123-2328`) with its helpers `_safe_uptime_seconds`, `_safe_project_version`, `_safe_config_file_path`, `_safe_web_ui_env_overrides`, `_safe_build_info`, `_classify_last_error` (the regexes: port by hand, check `re.IGNORECASE` and `$` quirks), `_safe_per_provider_snapshot`, `_safe_notification_latency_histograms`, `_safe_notification_summary`, `_safe_token_age_seconds` is shared with `system-host`: write it in `web/system_common.rs` and tell the other worker in your API map.
- `GET /api/system/metrics` (`:2328-2403`) and the whole Prometheus renderer (`:56-150`, `:642-1383`): label escaping, value formatting (`inf`, `nan`, floats like Python `repr`), histogram buckets, the SSE counters, the notification provider samples, the MCP tool call metrics. The output is text, compared byte for byte.
- `GET /api/system/log-level` and `POST /api/system/log-level` (`:2403-2646`).
- `GET /api/system/recent-logs` (`:2939-3046`).
- Read `mcp_tool_call_metrics.py` (the MCP worker ports it; read their API map `docs/rust-rewrite/api/mcp.md` if merged, else define the small trait you need for reading its snapshot) and the logging API (`api/logging.md`): `recent_logs`, `recent_error_stats`, `set_runtime_level`, `current_level`.

## Rust modules you own

`crates/ai-intervention-agent/src/web/routes/system/{health,metrics,log_level,recent_logs}.rs`, `web/prometheus.rs` (the renderer as pure functions over plain structs), `web/system_common.rs`. The `system-host` worker adds `routes/system/{open_config,network_url,ios_a2hs,token}.rs` and edits `routes/system/mod.rs` too: keep your lines in `mod.rs` to the module list and one `router()` function that you name `observability_router`.

## Details that need care

- The health route reads many other parts (tasks, notifications, SSE stats, config, process info). Read each through the Rust API of its slice. Where the part does not exist yet (the SSE bus is a placeholder until the `sse` slice merges), define a narrow trait in your module and a fake for tests.
- Moving numbers (uptime, ages, latencies) go through the clock in the state. Mark moving values `fuzzy` in scenarios.
- The auth rules of these routes (`_is_authorized`, loopback only, token): read how the Python route decides, and reuse webcore's pieces.
- Prometheus text: every float goes through `pycompat::float_repr`-like rules in the places where Python uses `repr` or `str`, and through the exact format strings elsewhere.

## Tests you must write

Vectors for the renderer helpers (label escape, value format, histogram buckets, family renderers, the classification regexes) with structured generators; vectors for the whole `_render_prometheus_metrics` output fed with fake providers (record from Python with monkeypatched sources, deterministic); scenarios (`system_obs_*`) for each route, auth case and error.

## Out of scope

The routes of `system-host`, the SSE bus, the notification manager.
