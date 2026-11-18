# Performance

> Simplified Chinese: [`performance.zh-CN.md`](performance.zh-CN.md)

This page describes how the MCP server and Web UI keep cold start fast, how static
assets are built and served, and how to measure regressions.

## MCP server cold start

### Lazy imports

Heavy optional dependencies are not imported at process start. The first code path
that needs a library pays a one-time `import`: inside the handler, or on the first
use of a small proxy object. `importlib.util.find_spec` only checks that a module
exists. It does not run the module. Examples:

- `web_ui_routes/notification.py` checks with `find_spec` that the notification
  modules exist (`NOTIFICATION_AVAILABLE`) and loads them on first use.
- `notification_providers.py` reaches `httpx` through a proxy (`_LazyHttpx`) that
  imports the library on the first attribute access.
- MCP SDK types via `_lazy_mcp_types()` in `server_config.py`.
- `WebFeedbackUI._init_swagger_lazy()` imports `flasgger` when the Web UI is built, and only when
  `AI_AGENT_ENABLE_SWAGGER` is on.
- `httpx` stays off the `service_manager` import path (see `tests/test_lazy_httpx_r25_2.py`).

The first use of a lazy path can cost tens of milliseconds. That cost sits behind user
or network latency on `interactive_feedback`.

### Web UI subprocess

`WebFeedbackUI.run()` starts Flask listen before mDNS registration finishes. A daemon
thread named `ai-agent-mdns-register` calls `_start_mdns_if_needed` in the background.

### Inline locale on first paint

When `[web_ui] language ∈ {'en', 'zh-CN', 'zh-TW'}` (anything except `'auto'`),
`_get_template_context` inlines the matching `static/locales/<lang>.json` as
`window._AIIA_INLINE_LOCALE` (with `<` escaped as `\u003c`). The default `'auto'`
setting does not inline; the browser fetches the locale file instead.

### Task queue stats

`TaskQueue` defaults to `max_tasks=10`. `get_task_count()` walks the queue under a
read lock; the project does not keep maintained pending/active/completed counters.
Revisit maintained counters only after a benchmark shows queue stats as a bottleneck
at a materially larger `max_tasks`, and add concurrent transition tests before
changing the model. See `tests/test_task_queue_counter_decision_r452.py`.

### Measure import cost

Profile a cold interpreter:

```bash
cd /path/to/ai-intervention-agent
uv run python -X importtime -c "from ai_intervention_agent import web_ui" 2> import.log
```

Sort `import.log` for the slowest modules. Pair this with the repo benchmarks below.

### Benchmark scripts

| Script | Role |
|--------|------|
| `scripts/perf_e2e_bench.py` | Measures cold import, spawn-to-listen, template render, `/api/health`, `/api/config` |
| `scripts/perf_gate.py` | Compares results to `tests/data/perf_e2e_baseline.json` |

```bash
uv run python scripts/perf_e2e_bench.py --format table
uv run python scripts/perf_e2e_bench.py --output /tmp/perf.json --quiet
uv run python scripts/perf_gate.py --results /tmp/perf.json
```

Update the baseline after a deliberate change:

```bash
uv run python scripts/perf_e2e_bench.py --output /tmp/perf.json --quiet
uv run python scripts/perf_gate.py --results /tmp/perf.json \
  --update-baseline --baseline tests/data/perf_e2e_baseline.json
```

`perf_gate.py` fails when the current median is more than `max(baseline × pct_threshold, abs_floor_ms)` above the baseline median.
Defaults: `pct_threshold = 0.30`, `abs_floor_ms = 5.0`. The baseline JSON may set per-benchmark
`thresholds`.

Benchmark names in `perf_e2e_bench.py`:

| Name | What it measures |
|------|------------------|
| `import_web_ui` | Subprocess `from ai_intervention_agent import web_ui` |
| `web_ui_construct` | `WebFeedbackUI(...)` after import |
| `web_ui_route_setup` | Route, security header and Markdown setup, added up |
| `socket_listen_after_construct` | Dev server listen after construct |
| `spawn_to_listen` | `python -m ai_intervention_agent.web_ui` until socket listen |
| `html_render` | `_get_template_context()` + `render_template()` |
| `api_health_round_trip` | GET `/api/health` on localhost |
| `api_config_round_trip` | GET `/api/config` on localhost |

Recorded medians in `tests/data/perf_e2e_baseline.json` are a local release gate, not a CI
hardware contract. Read `_meta.environment` when numbers drift.

### Cold-start test budgets

`tests/test_feat_cold_start_perf_baseline_r344.py` caps three steps and the full sequence
(milliseconds):

| Step | Budget |
|------|--------|
| First read of the configuration (`get_config()`) | 1000 |
| Create `NotificationManager` | 500 |
| Create `TaskQueue` | 500 |
| Full sequence in a new process | 5000 (6000 on GitHub Actions with `AIIA_CI_GATE_WITH_COVERAGE=1`) |

The full sequence imports `ai_intervention_agent.web_ui` and `ai_intervention_agent.server`
(the `mcp` object) first, then runs the three steps above. The test does not time the two
imports on their own, because a second import in the same process is not cold.

## Web asset pipeline

### Minified siblings

`scripts/minify_assets.py` writes `.min.js` / `.min.css` next to sources under
`static/js` and `static/css`. Flask prefers the minified file when you request
`multi_task.js` or `main.css`. Skips include existing `.min.*`, `prism-*`, `tex-mml-*`,
and `marked.js`.

```bash
uv run python scripts/minify_assets.py
uv run python scripts/minify_assets.py --check    # exit 1 if stale
uv run python scripts/minify_assets.py --force    # ignore mtime
```

Pre-commit hook `check-static-minified-fresh` runs `--check` on `static/css` and `static/js`.

### Precompressed gzip and Brotli

`scripts/precompress_static.py` scans `static/css`, `static/js`, `static/locales`, and
`static/lottie`. It skips files under 500 bytes (`MIN_SIZE_BYTES`) and compressed
extensions (`.gz`, `.br`, images, fonts, etc.). Gzip uses level 9 with `mtime=0`.
Brotli uses quality 11 when `brotli>=1.2.1` is installed (`pyproject.toml`).

```bash
uv run python scripts/precompress_static.py
uv run python scripts/precompress_static.py --check
uv run python scripts/precompress_static.py --clean
uv run python scripts/precompress_static.py --no-brotli
```

`_send_with_optional_gzip` in `web_ui_routes/static.py` serves `br` when the client
accepts Brotli and a `.br` file exists, else `gzip` + `.gz`, else the raw file. It sets
`Vary: Accept-Encoding`.

Pre-commit hook `check-static-precompress-fresh` runs `--check` when a file under `static/css`,
`static/js`, or `static/locales` changes. A change under `static/lottie` does not start it, so run
`--check` by hand after one.

### Cache-Control and ETag

Static CSS and JS (`/static/css/<file>`, `/static/js/<file>`):

- With `?v=` query: `Cache-Control: public, max-age=31536000, immutable`
- Without `?v=`: `Cache-Control: public, max-age=86400`

`/offline.html` uses `public, max-age=600`. `/manifest.webmanifest` uses `public, max-age=3600`.
The notification service worker route uses `no-cache, no-store, must-revalidate`.

Flask `send_from_directory` adds an `ETag` on static responses. Clients can send
`If-None-Match` and receive `304 Not Modified` (`tests/test_static_cache_headers_r56.py`).

### Critical preload

`src/ai_intervention_agent/templates/web_ui.html` preloads core scripts (for example `app.js`, `multi_task.js`,
`i18n.js`, `state.js`) with `<link rel="preload" as="script">`. Preload `href` values must
match the later `<script src>` bytes, including `?v=` (`tests/test_critical_preload_r21_1.py`).

### Service worker caching

`static/js/notification-service-worker.js` registers from `notification-manager.js` when
`serviceWorker` exists and the page is a secure context. Constants:

| Constant | Value |
|----------|-------|
| `STATIC_CACHE_NAME` | `aiia-static-v2` |
| `OFFLINE_CACHE_NAME` | `aiia-offline-v7` |
| `OFFLINE_FALLBACK_URL` | `/offline.html` |
| `MAX_ENTRIES` | 200 |

`CACHE_FIRST_PATTERNS` covers `/static/css/`, `/static/js/`, `/static/lottie/`,
`/static/locales/`, `/static/images/`, `/icons/`, `/sounds/`, `/fonts/`, and
`/manifest.webmanifest`.

Behavior:

- GET only, same origin only.
- Skips requests whose `Accept` contains `text/event-stream` (SSE).
- Whitelisted static assets use stale-while-revalidate (`tests/test_sw_static_cache_r21_2.py`).
- Navigation failures serve cached `/offline.html` from `OFFLINE_CACHE_NAME`.
- Bump `OFFLINE_CACHE_NAME` or edit the worker script to refresh the offline page.

The worker does not cache `/api/*` or HTML documents.

### Heavy assets and offline use

Large bundles stay in-tree for offline and air-gapped installs:

- `packages/vscode/mathjax` (MathJax) for VSIX math rendering.
- `packages/vscode/vendor/terminal-notifier` for the macOS notification banner.
- `src/ai_intervention_agent/static/js/tex-mml-chtml.js` (served compressed, loaded on demand).

Budgets: `tests/test_vscode_heavy_asset_budget_r452.py`. Packed VSIX size:
`tests/test_vscode_vsix_size_budget.py`.

CDN offload is out of scope for the default offline contract.

### Related tests

| Area | Test file |
|------|-----------|
| Brotli negotiation | `tests/test_brotli_precompress_r21_4.py` |
| Gzip / static send | `tests/test_static_compression_r20_14d.py` |
| Browser FCP helpers | `tests/test_browser_perf_r20_12.py` |
| VS Code activation | `tests/test_vscode_perf_r20_13.py` |
| Cross-process SSE | `tests/test_cross_process_perf_r20_14c.py` |
| Perf gate | `tests/test_perf_gate_r20_14a.py` |
| E2E bench | `tests/test_perf_e2e_bench_r20_14a.py` |
