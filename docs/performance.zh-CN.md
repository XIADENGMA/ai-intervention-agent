# 性能

> English: [`performance.md`](performance.md)

说明 MCP 服务与 Web UI 如何控制冷启动、静态资源如何构建与下发，以及如何测量回归。

## MCP 服务冷启动

### 延迟导入

进程启动时不导入重型可选依赖。第一条需要某个库的代码路径才做一次性 `import`：
在处理函数里导入，或在第一次用到一个小代理对象时导入。`importlib.util.find_spec`
只检查模块是否存在，不会运行模块。例如：

- `web_ui_routes/notification.py` 用 `find_spec` 检查通知模块是否存在
  （`NOTIFICATION_AVAILABLE`），第一次用到时才加载它们。
- `notification_providers.py` 通过代理对象（`_LazyHttpx`）访问 `httpx`，第一次访问属性时才导入这个库。
- `server_config.py` 的 `_lazy_mcp_types()`。
- `WebFeedbackUI._init_swagger_lazy()` 在构造 Web UI 时才导入 `flasgger`，而且只在
  `AI_AGENT_ENABLE_SWAGGER` 为真时导入。
- `service_manager` 导入路径上不放 `httpx`（见 `tests/test_lazy_httpx_r25_2.py`）。

惰性路径首次使用可能多花几十毫秒，通常隐藏在 `interactive_feedback` 的网络或用户延迟之后。

### Web UI 子进程

`WebFeedbackUI.run()` 在 mDNS 注册完成前先进入 Flask 监听。名为
`ai-agent-mdns-register` 的后台守护线程调用 `_start_mdns_if_needed`。

### 首屏内联 locale

当 `[web_ui] language ∈ {'en', 'zh-CN', 'zh-TW'}`（非 `'auto'`）时，
`_get_template_context` 把对应 `static/locales/<lang>.json` 内联为
`window._AIIA_INLINE_LOCALE`（`<` 转义为 `\u003c`）。默认 `'auto'` 不内联，由浏览器
拉取 locale 文件。

### 任务队列统计

`TaskQueue` 默认 `max_tasks=10`。`get_task_count()` 在读锁下扫描队列；项目不维护
pending/active/completed 计数器。只有在基准测试表明在更大的 `max_tasks` 下队列统计
成为瓶颈时，再考虑维护型 counter，并在改数据模型前补上并发状态转换测试。见
`tests/test_task_queue_counter_decision_r452.py`。

### 测量 import 开销

在全新解释器里 profiling：

```bash
cd /path/to/ai-intervention-agent
uv run python -X importtime -c "from ai_intervention_agent import web_ui" 2> import.log
```

按 `import.log` 找最慢的模块，并与下文基准脚本对照。

### 基准脚本

| 脚本 | 作用 |
|------|------|
| `scripts/perf_e2e_bench.py` | 冷 import、spawn-to-listen、模板渲染、`/api/health`、`/api/config` |
| `scripts/perf_gate.py` | 对比 `tests/data/perf_e2e_baseline.json` |

```bash
uv run python scripts/perf_e2e_bench.py --format table
uv run python scripts/perf_e2e_bench.py --output /tmp/perf.json --quiet
uv run python scripts/perf_gate.py --results /tmp/perf.json
```

有意改动后更新基线：

```bash
uv run python scripts/perf_e2e_bench.py --output /tmp/perf.json --quiet
uv run python scripts/perf_gate.py --results /tmp/perf.json \
  --update-baseline --baseline tests/data/perf_e2e_baseline.json
```

`perf_gate.py` 在当前 median 比基线 median 高出超过 `max(baseline × pct_threshold, abs_floor_ms)` 时失败。
默认 `pct_threshold = 0.30`，`abs_floor_ms = 5.0`。基线 JSON 可用 `thresholds` 对单个基准项
单独收紧。

`perf_e2e_bench.py` 里各基准项的名称：

| 名称 | 测量内容 |
|------|----------|
| `import_web_ui` | 子进程 `from ai_intervention_agent import web_ui` |
| `web_ui_construct` | import 后构造 `WebFeedbackUI(...)` |
| `web_ui_route_setup` | 路由、安全响应头和 Markdown 配置三段耗时之和 |
| `socket_listen_after_construct` | 构造后 dev server 监听 |
| `spawn_to_listen` | `python -m ai_intervention_agent.web_ui` 至 socket 监听 |
| `html_render` | `_get_template_context()` + `render_template()` |
| `api_health_round_trip` | 本机 GET `/api/health` |
| `api_config_round_trip` | 本机 GET `/api/config` |

`tests/data/perf_e2e_baseline.json` 里的 median 是本地发布门禁，不是 CI 机器契约。数字
漂移时先看 `_meta.environment`。

### 冷启动测试预算

`tests/test_feat_cold_start_perf_baseline_r344.py` 给三个步骤和完整序列设上限（毫秒）：

| 步骤 | 预算 |
|------|------|
| 首次读取配置（`get_config()`） | 1000 |
| 创建 `NotificationManager` | 500 |
| 创建 `TaskQueue` | 500 |
| 在新进程里跑完整序列 | 5000（GitHub Actions 且 `AIIA_CI_GATE_WITH_COVERAGE=1` 时为 6000） |

完整序列先导入 `ai_intervention_agent.web_ui` 和 `ai_intervention_agent.server`（即
`mcp` 对象），再跑上面三步。测试不单独给这两个导入计时，因为同一进程里的第二次导入不是
冷启动。

## Web 静态资源管线

### 压缩旁路 `.min.*`

`scripts/minify_assets.py` 在 `static/js`、`static/css` 旁写入 `.min.js` / `.min.css`。
Flask 在请求 `multi_task.js`、`main.css` 等时优先返回 min 文件。跳过已有 `.min.*`、
`prism-*`、`tex-mml-*`、`marked.js` 等。

```bash
uv run python scripts/minify_assets.py
uv run python scripts/minify_assets.py --check    # stale 则 exit 1
uv run python scripts/minify_assets.py --force    # 忽略 mtime
```

pre-commit 钩子 `check-static-minified-fresh` 对上述目录跑 `--check`。

### 预压缩 gzip / Brotli

`scripts/precompress_static.py` 扫描 `static/css`、`static/js`、`static/locales`、
`static/lottie`。小于 500 字节（`MIN_SIZE_BYTES`）及已是压缩格式的扩展名会跳过。
gzip 为 level 9、`mtime=0`；已安装 `brotli>=1.2.1`（`pyproject.toml`）时 Brotli
quality 11。

```bash
uv run python scripts/precompress_static.py
uv run python scripts/precompress_static.py --check
uv run python scripts/precompress_static.py --clean
uv run python scripts/precompress_static.py --no-brotli
```

`web_ui_routes/static.py` 的 `_send_with_optional_gzip` 按客户端能力优先发 `.br`，其次
`.gz`，否则原文，并设置 `Vary: Accept-Encoding`。

pre-commit 钩子 `check-static-precompress-fresh` 在 `static/css`、`static/js` 或 `static/locales` 下的文件变更时跑 `--check`。
`static/lottie` 下的变更不会触发它，改完要手动跑一次 `--check`。

### Cache-Control 与 ETag

静态 CSS/JS（`/static/css/<file>`、`/static/js/<file>`）：

- 带 `?v=`：`Cache-Control: public, max-age=31536000, immutable`
- 无 `?v=`：`Cache-Control: public, max-age=86400`

`/offline.html` 为 `public, max-age=600`；`/manifest.webmanifest` 为
`public, max-age=3600`；通知 service worker 路由为 `no-cache, no-store, must-revalidate`。

Flask `send_from_directory` 为静态响应附带 `ETag`；客户端可发 `If-None-Match` 收
`304 Not Modified`（`tests/test_static_cache_headers_r56.py`）。

### 关键资源 preload

`src/ai_intervention_agent/templates/web_ui.html` 用 `<link rel="preload" as="script">` 预加载核心脚本（如
`app.js`、`multi_task.js`、`i18n.js`、`state.js`）。preload 的 `href` 必须与后续
`<script src>` 字节一致，含 `?v=`（`tests/test_critical_preload_r21_1.py`）。

### Service Worker 缓存

`static/js/notification-service-worker.js` 在 `serviceWorker` 可用且安全上下文下由
`notification-manager.js` 注册。常量：

| 常量 | 值 |
|------|-----|
| `STATIC_CACHE_NAME` | `aiia-static-v2` |
| `OFFLINE_CACHE_NAME` | `aiia-offline-v7` |
| `OFFLINE_FALLBACK_URL` | `/offline.html` |
| `MAX_ENTRIES` | 200 |

`CACHE_FIRST_PATTERNS` 覆盖 `/static/css/`、`/static/js/`、`/static/lottie/`、
`/static/locales/`、`/static/images/`、`/icons/`、`/sounds/`、`/fonts/`、
`/manifest.webmanifest`。

行为要点：

- 仅 GET、仅同源。
- `Accept` 含 `text/event-stream` 的请求不拦截（SSE）。
- 白名单静态资源走 stale-while-revalidate（`tests/test_sw_static_cache_r21_2.py`）。
- 导航失败时从 `OFFLINE_CACHE_NAME` 返回已缓存的 `/offline.html`。
- 改离线页内容时 bump `OFFLINE_CACHE_NAME` 或更新 worker 脚本。

不缓存 `/api/*` 与 HTML 文档。

### 大资源与离线场景

大包留在仓库内，满足离线与隔离网络：

- `packages/vscode/mathjax`（MathJax）：VSIX 内公式渲染。
- `packages/vscode/vendor/terminal-notifier`：macOS 通知横幅。
- `src/ai_intervention_agent/static/js/tex-mml-chtml.js`：预压缩、按需加载。

预算见 `tests/test_vscode_heavy_asset_budget_r452.py`；VSIX 体积见
`tests/test_vscode_vsix_size_budget.py`。

默认不把静态资源换 CDN，以免破坏离线契约。

### 相关测试

| 领域 | 测试文件 |
|------|----------|
| Brotli 协商 | `tests/test_brotli_precompress_r21_4.py` |
| gzip / 静态下发 | `tests/test_static_compression_r20_14d.py` |
| 浏览器首屏 | `tests/test_browser_perf_r20_12.py` |
| VS Code 激活 | `tests/test_vscode_perf_r20_13.py` |
| 跨进程 SSE | `tests/test_cross_process_perf_r20_14c.py` |
| 性能门禁 | `tests/test_perf_gate_r20_14a.py` |
| E2E bench | `tests/test_perf_e2e_bench_r20_14a.py` |
