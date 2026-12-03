# System observability slice: API map

This page maps the routes that report on the running server (health, Prometheus metrics, log level, recent logs) and the helpers behind them from `web_ui_routes/system.py` to their Rust port. The `system-host` slice and any other caller port from it.

- Python: `web_ui_routes/system.py`. The renderer (56-150, 642-1383), the helpers of the health route (153-640, without the editor block 174-192), the access helpers (1384-1470) and the views `system_health` (2123), `system_metrics` (2328), `system_log_level_get` (2403), `system_log_level_post` (2472) and `recent_logs` (2939).
- Rust: `ai_intervention_agent::web::{system_common, system_health, prometheus}` in `crates/ai-intervention-agent/src/web/`, and the four routes `web/routes/system/{health,metrics,log_level,recent_logs}.rs`. `routes/system/mod.rs` lists them behind `observability_router()`.
- Out of scope: the host half of `system.py` (`system-host`), `sse_stats` (the `sse` slice), the notification manager, and the bus.

## Wiring

```rust
// web/routes/mod.rs merges the router of this slice. system-host adds host_router() beside it.
.merge(system::observability_router())

// For system-host and any other route that needs the same checks:
use crate::web::system_common::{
    compute_age_seconds_from_iso, is_authorized, round_digits, safe_token_age_seconds,
};

if !is_authorized(&state, &facts) { /* 403, before the body is read */ }
let age: Option<i64> = safe_token_age_seconds(&state);
let age = compute_age_seconds_from_iso(stamp, state.clock.as_ref());
```

Note for the `system-host` worker. `safe_token_age_seconds` and `compute_age_seconds_from_iso` live in `web/system_common.rs`, and brief W15 says to use that file when it exists. So do `is_authorized`, `is_loopback_request`, `is_api_token_authorized`, `uptime_seconds`, `project_version`, `build_info`, `config_file_path` and `round_digits`. `routes/system/mod.rs` holds my four `mod` lines and `observability_router()`. Add your `mod` lines and `host_router()` below them.

## What changes for a caller

1. The checks take their inputs. `_is_authorized()` read Flask globals. `is_authorized(&AppState, &RequestFacts)` reads the state and the facts that the pipeline attached to the request.
2. Time comes from the clock of the state. `compute_age_seconds_from_iso` takes a `&dyn Clock`. `uptime_seconds(now, started)` takes both times, and the route reads the clock for `now`.
3. The renderer and the health report are pure. `prometheus::render(&Sources)` and `system_health::health_report(&HealthInputs)` take plain structs. The routes build them. Vectors feed them without a server.
4. Python's `500` answers of these views have no counterpart. A source here is a typed call that cannot fail. The metrics view already answered `200` whatever failed, and it still does.
5. `round(x, n)` of Python is `system_common::round_digits(x, n)`. `format!("{:.n}")` is not the same. It decides a tie on the shortest text of the value, and Python decides on the exact binary value, half to even.
6. The routes read the counters of the bus after `state.events.settle().await`, as the `sse` map asks.

## `system.py`: shared helpers

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | none | In this half the module logs only in the `500` paths and when an emit fails. Neither exists here. |
| `get_config()` | `state.config` (`ConfigHandle`), read with `snapshot()` | The lazy proxy only kept the import patchable. |
| `_resolve_loopback_ips()` | `system_common::LOOPBACK_NAMES` (private) | The same four names. It is a list of names and not the test of the access list: `127.0.0.2` is loopback to the access list and is not in it. |
| `_get_client_ip()` | `RequestFacts::client_ip` (webcore) | |
| `_visitor_is_hidden()` | `RequestFacts::visitor_is_hidden` (webcore) | |
| `_is_loopback_request()` | `system_common::is_loopback_request(&RequestFacts) -> bool` | A visitor that a proxy on this computer did not name is not loopback. |
| `_get_configured_api_token()` | `web::guard::configured_api_token(&AppState)` (webcore) | |
| `_extract_request_api_token()` | `web::auth::extract_presented_token(authorization, x_api_token)` (webcore) | |
| `_is_api_token_authorized()` | `system_common::is_api_token_authorized(&AppState, &RequestView) -> bool` | A token that is not set, or is shorter than 16 characters, authorizes nobody. |
| `_is_authorized()` | `system_common::is_authorized(&AppState, &RequestFacts) -> bool` | This computer or the token. A wrong token from this computer still passes. |
| `_safe_uptime_seconds()` | `system_common::uptime_seconds(now, started) -> f64` | Three decimals through `round_digits`. `process_meta::process_started_at_unix()` gives `started`. The `None` of a failed clock has no counterpart. |
| `_safe_project_version()` | `system_common::project_version() -> Option<String>` | `CARGO_PKG_VERSION`, which is `1.9.2`. |
| `_safe_config_file_path()` | `system_common::config_file_path(&AppState) -> Option<String>` | `state.config.path()`. `None` for a configuration that has no file. |
| `_safe_web_ui_env_overrides()` | `config::env::active_web_ui_overrides(&ProcessEnv)` | The `config` slice ported it. This slice calls it. |
| `_safe_build_info()` | `system_common::build_info() -> BuildInfo` | `process_meta::resolve_build_info()`. |
| `_compute_age_seconds_from_iso(rotated_at)` | `system_common::compute_age_seconds_from_iso(&str, &dyn Clock) -> Option<i64>` | Every `Z` becomes `+00:00`, then `datetime.fromisoformat` rules. `None` for an empty text, a text that Python refuses, a stamp with no UTC offset and a stamp in the future. A stamp less than one second ahead is age 0. The argument that is not a string has no counterpart. |
| `_safe_token_age_seconds()` | `system_common::safe_token_age_seconds(&AppState) -> Option<i64>` | `None` when the token is shorter than 16 characters or the stamp gives no age. It is the `age_seconds` of `api-token-info` too. |
| none | `system_common::round_digits(f64, u32) -> f64` | Python `round`. Rust only. |

## The health route

| Python | Rust | Notes |
| --- | --- | --- |
| `_HOST_DETAIL_FIELDS` | the three `filter(shown)` calls in `health_report` | `config_file_path`, `web_ui_env_overrides` and `build` are `null` for a visitor who is not authorized. `version` and `uptime_seconds` show to all. |
| `_HEALTH_PER_PROVIDER_KEYS` | `system_health::PROVIDER_KEYS` (private) | `bark`, `web`, `sound`, `system`. |
| `_HEALTH_ERROR_CLASS_VALUES` | the literals that `classify_last_error` returns | Nothing reads the tuple. It has no constant. |
| `_LAST_ERROR_STATUS_RE`, `_LAST_ERROR_PREFIX_STATUS_RE` | `status_code_in_text`, `status_code_at_start` (private) | Matchers by hand, no `regex` crate. `\d` takes digits of any script and `\s` takes the white space of Unicode, as `re` does for text. The patterns have no flags, so the `IGNORECASE` and `$` quirks of the brief do not apply. |
| `_LAST_ERROR_NETWORK_KEYWORDS` | `system_health::NETWORK_KEYWORDS` (private) | |
| `_classify_last_error(text)` | `system_health::classify_last_error(Option<&str>) -> Option<&'static str>` | Order: `not_registered`, `server_error` and `client_error`, `timeout`, `network_error`, `unknown`. A missing or empty text has no class. |
| `_safe_per_provider_snapshot(...)` | `system_health::ProviderHealth` through the private `per_provider_snapshot` | |
| `_safe_notification_summary(now)` | `system_health::notification_summary(&Value, now) -> Option<NotificationSummary>` | Takes the `Value` that `NotificationManager::get_status()` returns. `None` when the status is not an object or a count in it cannot be read. The check is then `ok: false` and the status `unhealthy`. |
| `_safe_notification_latency_histograms()` | `NotificationManager::get_provider_latency_histograms_snapshot()` | The `notify` slice owns it. The wrapper that turned a failure into `{}` has no counterpart. |
| the status rules inside `system_health` | `system_health::{decide_status, Health, HealthInputs, HostDetails, SseBusCheck, TaskQueueCheck, RecentErrorsCheck, health_report}` | `unhealthy` (`503`) when a check failed. `degraded` for a discarded subscriber, an error line in the last five minutes, or a notifier that is on, has finalized 30 events and delivers under 80 percent. |
| `system_health` view, `@self.limiter.limit("120 per minute")` | `routes/system/health.rs`, `Policy::Per("120 per minute")` | Answers `200`. The `503` branch is reachable through `health_report` only, and the vectors prove it. |

## The Prometheus renderer and the metrics route

| Python | Rust | Notes |
| --- | --- | --- |
| `_PROM_INF`, `_PROM_NEG_INF` | `f64::INFINITY`, `f64::NEG_INFINITY` | Written `+Inf`, `-Inf` and `NaN`. |
| `_SSE_COUNTER_FIELD_SPECS`, `_SSE_GAUGE_FIELD_SPECS` | `prometheus::SSE_COUNTERS`, `SSE_GAUGES` (private) | |
| `_SSE_LATENCY_QUANTILE_SPECS` | inside `sse_lines` | |
| `_NOTIFICATION_PROVIDER_FIELD_SPECS` | `prometheus::PROVIDER_FAMILIES` (private) | |
| `_get_mcp_tool_call_metrics_module()` | `mcp::metrics::{tool_call_stats, latency_snapshot}` | The recorder of the `mcp` slice. In a web process nobody records, so the `aiia_mcp_*` families are absent, as in Python. |
| `_PROM_LABEL_ESCAPES`, `_escape_prom_label_value` | `prometheus::escape_label_value(&str) -> String` | Backslash, then quote, then newline. |
| `_PromSample` | `prometheus::Sample { labels, value }` | `labels` keeps the order of the Python dict. No labels is an empty vector. |
| `_PromHistogramObservation` | `prometheus::Observation { labels, buckets, count, sum_seconds }` | |
| `_format_prom_labels` | `prometheus::format_labels` | |
| `_format_prom_histogram_bucket_labels` | `prometheus::format_histogram_bucket_labels` | `le` comes first. A label named `le` in the data keeps that place and replaces the bound with its own value, as `{"le": bound, **labels}` does. |
| `_format_prom_value` | `prometheus::format_value(Number) -> String` | `Number::{Int, Float}`. Floats go through `pycompat::float_repr`. |
| `_prom_histogram_bucket_keys` | inside `format_histogram_family` | Sorted by value. A last bucket of `+Inf` is added with the count when it is missing. The branches for 0 to 2 buckets are the general rule. |
| `_format_prom_metric` | `prometheus::format_metric` | |
| `_format_prom_metric_family` | `prometheus::format_metric_family` | One `HELP` and one `TYPE` line, then the samples. No sample gives no text. |
| `_format_prom_histogram_family` | `prometheus::format_histogram_family` | `_bucket`, `_sum`, `_count`. |
| `_iter_notification_provider_metric_samples` | `notification_lines` (private) | |
| `_iter_sse_emit_by_type_samples` | inside `sse_lines` | |
| `_iter_mcp_tool_call_samples` | `tool_lines` (private) | |
| `_iter_notification_latency_histogram_observations` | `notification_latency_lines` (private) | |
| `_iter_mcp_tool_latency_histogram_observations` | `tool_lines` (private) | |
| `_render_prometheus_metrics()` | `prometheus::render(&Sources) -> String` | Pure. `Sources` holds every figure as the route read it. `None` leaves a family out. |
| `system_metrics` view, `@self.limiter.limit("120 per minute")` | `routes/system/metrics.rs`, `Policy::Per("120 per minute")` | `Content-Type: text/plain; version=0.0.4; charset=utf-8` is `prometheus::CONTENT_TYPE`. The route has no source gate. |

## The log level routes and the recent logs

| Python | Rust | Notes |
| --- | --- | --- |
| `system_log_level_get`, `@self.limiter.limit("60 per minute")` | `routes/system/log_level.rs`, `read_level`, `Policy::Per("60 per minute")` | Open to every visitor. The `500` answer has no counterpart. |
| `system_log_level_post`, `@self.limiter.limit("30 per minute")` | `routes/system/log_level.rs`, `change_level`, `Policy::Per("30 per minute")` | The order is the order of Python: the visitor, then the body, then the level, then the change, then the event. The two methods have a counter each, as the two views of Python do. The `500` answers and the failed emit have no counterpart. |
| the `log_level_changed` emit | `state.events.emit("log_level_changed", ...)` | `changed_by` is the client address, or `unknown` when it is empty. |
| `apply_runtime_log_level(level)` | `logging::set_runtime_level(&str)` | The `logging` slice owns it. Its error text is the `400` text of the route. |
| `recent_logs`, `@self.limiter.limit("30 per minute")` | `routes/system/recent_logs.rs`, `Policy::Per("30 per minute")` | The route has no source gate. The `500` answer has no counterpart. |

## Rust only

- `web/system_health.rs`. The pieces of the health route that Python kept inside the view, as pure code that the vectors can reach.
- `routes/system/mod.rs::observability_router()`.
- `system_common::round_digits`.

## Tests and scenarios

| What | Where |
| --- | --- |
| Vectors of the renderer helpers: label escape (148), labels (407), bucket labels (500), value (638), metric (300), family (250), histogram family (400) | `tools/golden/vectors/system_obs_prom.py`, `contract/vectors/system_obs_prom.json.gz`, `tests/vectors_system_obs_prom.rs` |
| Vectors of the whole text with fake sources, byte for byte (161) | `system_obs_render.py`, `system_obs_render.json.gz`, `tests/vectors_system_obs_render.rs` |
| Vectors of the error classes (3855) | `system_obs_classify.py`, `system_obs_classify.json.gz`, `tests/vectors_system_obs_classify.rs` |
| Vectors of the health report, status and text (1200) | `system_obs_health.py`, `system_obs_health.json.gz`, `tests/vectors_system_obs_health.rs` |
| Vectors of `round` (2740), the stamp age (2220), the token rules (304), the env overrides (300) and the `limit` query through the whole app (221) | `system_obs_common.py`, `system_obs_common.json.gz`, `tests/vectors_system_obs_common.rs` |
| The routes in process: who sees what, the order of the checks, the event, the 400 table, the order of the ring, the limits | `tests/system_obs_routes.rs` |
| Scenarios on both servers | `contract/scenarios/system_obs_{health_stranger,log_level,log_level_auth,log_level_event,log_level_limits,methods,metrics,metrics_token_age,metrics_token_future,metrics_token_short,metrics_token_stamp,recent_logs}.json` |
| Scenario that waits for `service-web` | `system_obs_health_host_facts`, listed in `contract/pending.txt` |

The pending scenario differs in one field. `run_web` in `main.rs` builds the configuration without opening the file, so `config_file_path` is `null` where Python shows the path of `config.toml`. When `service-web` opens the file with `ConfigHandle::open`, remove the line from `contract/pending.txt` and check that `cargo xtask contract verify system_obs` passes.

## Quirks that were copied

1. The health route shows `config_file_path`, `web_ui_env_overrides` and `build` to a visitor on this computer or with the API token. The address that counts is the one in `X-Forwarded-For` when the peer is this computer. A request from this computer that names another address there is a stranger, so a reverse proxy on this computer hides the three fields from the visitors behind it.
2. A wrong token from this computer still passes. A token shorter than 16 characters authorizes nobody.
3. The log level change checks the visitor before it reads the body. A body that declares more than the limit of 101 MB is `403` for a stranger and `413` for this computer. The scenario declares 200000000 bytes.
4. A change to the level that is already in force still emits `log_level_changed`.
5. The `limit` of recent logs is stripped with the rules of Python before it is read as an integer. `\x1c` to `\x1f` are white space to the strip and `int()` refuses them, so `limit=%1C5` gives 5. A value from 1 to 200 counts. Zero, a negative number, a number over 200 and text all give the default of 50. They are not clamped.
6. `aiia_sse_emit_to_deliver_ms` has one `HELP` and one `TYPE` line for each quantile, so the text has two pairs. Copied as it is.
7. The notification latency and the tool latency families follow the rules of `_format_prom_histogram_family`: nothing makes `_count` agree with the `+Inf` bucket when the data brings its own.
8. `uptime_seconds` reads the clock again in the health route after the checks, as Python does. The two readings can differ.

## Found outside the slice

- `pycompat::float_repr` gives the wrong last digit for a double between 2^49 and 2^53 with a fraction when the shortest text ends on an exact tie. `1119282487916495.25` gives `...3` in Rust and `...2` in Python. The metrics values of the vectors avoid these doubles. The owner of `pycompat` should fix it and add the case to its vectors.
- `run_web` in `main.rs` calls neither `logging::init()` nor `configure_logging_from_config`. A live Rust server keeps the ring empty, so `recent-logs` returns nothing and `recent_errors` stays at zero. `service-web` should wire both.
- The JSON bodies of these routes are written by `web::json::flask_json`. A value that Python's `json` accepts and `serde_json` does not (`NaN`, `Infinity`, integers over 64 bits in an incoming body) is the `D1` divergence of the webcore map. No route here sends one.
