# 性能

> English: [`performance.md`](performance.md)

本页说明如何测量 Rust 服务和它的页面，每个数字从哪里来，以及服务如何下发静态文件。仓库没有
Rust 服务的基准门禁。Python 服务的基准脚本已移除，所以启动时间、内存或某个路由的响应时间变差
时，没有检查会失败。改动可能影响它们时，请在改动前后各测一次。

下面的数字来自这个程序的一次 release 构建，机器是搭载 Apple M3 Max（16 核）的 Mac，系统为
macOS 27。当时源码树的版本号还是 1.9.2，那时还没有以 2.0.0 发布。测量期间其他任务使平均负载保持在
30 到 35 之间。每个数字都取决于机器和负载，请在自己的机器上重新运行命令。

## 测量服务

### 构建

二进制内嵌 `build-ui` 写出的页面文件。先构建页面，再用 release profile 构建服务。

```bash
cargo xtask build-ui
cargo build --release -p ai-intervention-agent
ls -l target/release/ai-intervention-agent
```

二进制为 24,655,520 字节（版本 2.0.1，Rust 1.100.1，macOS arm64）。运行时不需要 Python，也不需要 Node.js。
cargo 用 `rust-objcopy` 去掉符号。这个工具起不来时，cargo 会打印 `stripping debug info with
rust-objcopy failed`，符号留在文件里：同一份源码在 `rust-objcopy` 找不到 `libLLVM.dylib` 时编出
27,763,096 字节，还留着 19,820 个符号（原因见 `docs/rust-rewrite/evidence/rust-objcopy-env.txt`）。

### 启动时间

用一个空的 home 目录启动服务，让它读不到你的配置，然后计时：从启动进程到 `/api/health` 第一次
应答。

```bash
HOME=$(mktemp -d) target/release/ai-intervention-agent web --port 18080 --prompt "" &
time until curl -sf -o /dev/null http://127.0.0.1:18080/api/health; do sleep 0.005; done
```

10 次运行的中位数为 21.5 ms，范围 15 ms 到 82 ms。

### 空闲服务的内存

在第一次应答 3 秒后读取常驻内存（RSS）。`$!` 是后台任务的进程号。

```bash
sleep 3; ps -o rss= -p $!
```

10 次运行的中位数为 15,080 KiB，范围 14,992 KiB 到 15,120 KiB。完成下一节的 120 个请求（表中 6
个路由各 20 个）后，同一个服务占用 29,840 KiB。用 `kill $!` 停止服务。

### 路由的响应时间

`curl` 会打印每次应答的耗时。默认限流为每个客户端、每个路由每秒 10 次、每分钟 60 次，静态路由
不受限。请错开请求，否则测到的是 `429` 应答的耗时。

```bash
for i in $(seq 20); do
  curl -s -o /dev/null -H 'Accept-Encoding: br' -w '%{http_code} %{time_total}\n' \
    http://127.0.0.1:18080/api/health
  sleep 0.15
done
```

换一个路径即可测其他路由。20 次应答的中位数，状态码均为 200：

| 路由 | 发送字节数 | 中位数 | 范围 |
| --- | --- | --- | --- |
| `/api/health` | 34 | 0.83 ms | 0.56 到 1.6 ms |
| `/api/config` | 229 | 0.84 ms | 0.66 到 20 ms |
| `/api/tasks` | 126 | 0.74 ms | 0.57 到 1.9 ms |
| `/` | 15,942 | 3.1 ms | 1.8 到 9.3 ms |
| `/static/css/main.css` | 13,801 | 0.82 ms | 0.61 到 18 ms |
| `/static/locales/en.json` | 6,497 | 0.85 ms | 0.57 到 3.2 ms |

页面 `/` 每次请求都由模板渲染并压缩，所以比其他路由慢。三个 API 路由的应答都不到 500 字节，服务
不压缩它们。两个静态文件按预压缩的 `.br` 副本发送。

### MCP 进程的启动

MCP 客户端启动二进制，通过 stdio 通信。计时从启动进程到一次 `initialize` 调用结束：

```bash
time (printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"probe","version":"0"}}}' \
  | HOME=$(mktemp -d) target/release/ai-intervention-agent > /dev/null)
```

10 次运行的中位数为 20 ms，范围 16 ms 到 58 ms。

### 页面体积

页面是一个 WebAssembly 模块加两个小脚本。`cargo xtask build-ui` 把文件写入
`crates/ai-intervention-agent/assets/wasm/`。`cargo xtask size-gate` 打印它们的大小，Brotli 总量
超过 430 KB（即 430,000 字节）的预算时失败。预算在 `xtask/src/ui.rs` 里设定。

```bash
cargo xtask size-gate
```

```text
file                raw        gzip      brotli
boot.js            1698         906         701
app.js           137195       20183       16606
app_bg.wasm     1291658      506012      402420
total           1430551      527101      419727
budget 430 KB = 430000 bytes brotli: ok
```

总量比预算少 10,273 字节。数字随编译器与平台变化：同一提交在 Linux 上是 418,842。`--budget-kb N` 可换一个预算试试，`--dir DIR` 可读取另一个目录。

`cargo xtask size-report` 会再构建一次页面并保留函数名，然后打印字节的去向：按段看代码和数据，
按 crate 和模块看代码，以及最大的函数和最大的数据段。`-n N` 设定每个列表显示的行数。它不写
`build-ui` 的任何文件，也不检查预算。

## 没有门禁的部分

`cargo xtask size-gate` 是 Rust 产品上唯一针对速度或体积的门禁。启动时间、内存和路由的响应时间都
没有检查会失败。VS Code 扩展有自己的体积预算：`tests/test_vscode_heavy_asset_budget_r452.py` 管
大资源，`tests/test_vscode_vsix_size_budget.py` 管打包后的 VSIX。

## 首次加载的页面

`/` 返回页面外壳。头部用 preload 预加载页面保留的三个库（`prism.css`、`marked.js`、
`prism.min.js`），preload 与使用它的标签带同一个 `?v=`。页面代码通过一个 module 脚本
`/static/js/wasm/boot.js?v=<12 位十六进制>` 加载。`boot.js` 用同一个 `?v=` 取 `app.js` 和
`app_bg.wasm`，所以三个文件不会来自两次不同的构建。

外壳为 97,590 字节，接受 Brotli 的客户端收到 15,942 字节。可用
`curl -s -H 'Accept-Encoding: br' -o /dev/null -w '%{size_download}\n' http://127.0.0.1:18080/`
测量。

当 `[web_ui] language ∈ {'en', 'zh-CN', 'zh-TW'}`（即不是 `'auto'`）时，页面把对应的
`static/locales/<lang>.json` 内联为 `window._AIIA_INLINE_LOCALE`，其中 `<` 转义为 `\u003c`。默认
的 `'auto'` 不内联，浏览器改为请求语言文件。

## 服务如何下发静态文件

### 压缩旁路 `.min.*`

`scripts/minify_assets.py` 在 `src/ai_intervention_agent/static/js` 和 `static/css` 下，于源文件
旁写出 `.min.js` 和 `.min.css`。`.min` 文件存在且未过期时，服务发送它而不是源文件。脚本跳过已有
的 `.min.*`、`prism-*`、`tex-mml-*` 和 `marked.js`。

```bash
uv run python scripts/minify_assets.py
uv run python scripts/minify_assets.py --check    # exit 1 if stale
uv run python scripts/minify_assets.py --force    # ignore mtime
```

pre-commit 钩子 `check-static-minified-fresh` 对 `static/css` 和 `static/js` 运行 `--check`。重写
后的 `.min` 文件比它的压缩副本新，所以运行 `minify_assets.py --force` 之后要再运行预压缩脚本。

### 预压缩 gzip 与 Brotli

`scripts/precompress_static.py` 扫描 `static/css`、`static/js`、`static/locales` 和
`static/lottie`。它跳过小于 500 字节的文件和已压缩的扩展名（`.gz`、`.br`、图片、字体等）。gzip
用级别 9 和 `mtime=0`。装有 `brotli` 包时，Brotli 用质量 11。

```bash
uv run python scripts/precompress_static.py
uv run python scripts/precompress_static.py --check
uv run python scripts/precompress_static.py --no-brotli
uv run python scripts/precompress_static.py --clean --dir /tmp/static-copy
```

`--clean` 会删除它扫描的目录下的全部副本，包括 git 里的副本。用 `--dir` 只清理一个目录，或用
`git checkout -- src/ai_intervention_agent/static` 恢复副本。`.gz` 文件的头部记录了操作系统。用
与写出已提交副本的版本不同的 Python 构建运行，可能重写源文件没有变化的 `.gz` 文件，压缩数据本身
不变。

客户端接受 Brotli 且副本未过期时，服务发送 `.br` 副本；否则发送 `.gz` 副本；再否则发送文件本身。
副本比源文件旧不超过 10 秒就算未过期，依据是二进制构建时这些文件的修改时间。每个应答都带
`Vary: Accept-Encoding`。`build-ui` 自己写出三个页面文件的 `.br` 与 `.gz` 副本。

500 字节及以上的页面或 JSON 应答没有预压缩副本，服务在每次请求时压缩。它的偏好顺序是 `zstd`、
`br`、`gzip`、`deflate`，Brotli 用质量 4。

`static/css`、`static/js` 或 `static/locales` 下的文件有变化时，pre-commit 钩子
`check-static-precompress-fresh` 运行 `--check`。`static/lottie` 下的变化不会触发它，所以改动后
请手动运行 `--check`。

### Cache-Control 与 ETag

| 路径 | `Cache-Control` |
| --- | --- |
| `/static/js/`、`/static/css/`、`/static/locales/`，带非空 `?v=` | `public, max-age=31536000, immutable` |
| 同样的目录，不带 `?v=` | `public, max-age=86400` |
| `/static/lottie/` | `public, max-age=2592000, immutable` |
| `/sounds/`、`/icons/`（`.ico` 除外） | `public, max-age=604800` |
| `/icons/*.ico` | `no-cache` |
| `/manifest.webmanifest` | `public, max-age=3600` |
| `/offline.html` | `public, max-age=600` |
| `/notification-service-worker.js` | `no-cache, no-store, must-revalidate`，并带 `service-worker-allowed: /` |
| `/favicon.ico` | `no-cache, no-store, must-revalidate` |

状态码为 400 及以上的静态应答带 `no-store`，浏览器不会把一个错误缓存一年。文件应答带 `ETag`，
客户端可发 `If-None-Match` 收 `304 Not Modified`。`/offline.html` 由模板渲染，没有 `ETag`。

### Service Worker 缓存

`serviceWorker` 可用且页面处于安全上下文时，页面注册 `/notification-service-worker.js`。worker
是文件 `static/js/notification-service-worker.js`。常量：

| 常量 | 值 |
| --- | --- |
| `STATIC_CACHE_NAME` | `aiia-static-v2` |
| `OFFLINE_CACHE_NAME` | `aiia-offline-v11` |
| `OFFLINE_FALLBACK_URL` | `/offline.html` |
| `OFFLINE_ASSET_URLS` | `/static/lottie/overview.json` |
| `MAX_ENTRIES` | 200 |

`CACHE_FIRST_PATTERNS` 覆盖 `/static/css/`、`/static/js/`、`/static/lottie/`、
`/static/locales/`、`/static/images/`、`/icons/`、`/sounds/`、`/fonts/` 和
`/manifest.webmanifest`。三个页面文件位于 `/static/js/wasm/` 下，所以 worker 像缓存其他脚本一样
缓存它们。

行为要点：

- 仅 GET、仅同源。
- `Accept` 含 `text/event-stream` 的请求不拦截（SSE）。
- 白名单静态资源走 stale-while-revalidate（`tests/test_sw_static_cache_r21_2.py`）。
- 安装时把 `/offline.html` 和 `OFFLINE_ASSET_URLS` 里的每个文件取进 `OFFLINE_CACHE_NAME`。离线页用这个文件画动画，
  服务不在时它必须已经在缓存里。对这类文件的请求先从这份缓存应答；安装时没取到的文件走网络，并存下来备下次用。
- 离线页或 `OFFLINE_ASSET_URLS` 里的文件有改动时，bump `OFFLINE_CACHE_NAME`
  （`tests/test_empty_and_offline_pages_reach_aa_r995.py` 为每个缓存名记着二者的摘要）。

worker 不缓存 `/api/*` 与 HTML 文档。

### 大资源与离线场景

大包留在仓库内，满足离线与隔离网络：

- `packages/vscode/mathjax`（MathJax）：VSIX 内公式渲染。
- `packages/vscode/vendor/terminal-notifier`：macOS 通知横幅。
- `src/ai_intervention_agent/static/js/tex-mml-chtml.js`：预压缩、按需加载。

这些文件的体积预算在 `tests/test_vscode_heavy_asset_budget_r452.py`。打包后 VSIX 的体积在
`tests/test_vscode_vsix_size_budget.py`。

默认不把静态资源换 CDN，以免破坏离线契约。

### 相关测试

| 领域 | 测试文件 |
| --- | --- |
| 静态路由、编码、条件请求 | `crates/ai-intervention-agent/tests/static_routes.rs` |
| 页面文件路由、`?v=` 与 CSP | `crates/ai-intervention-agent/tests/s1b_wasm_route.rs` |
| Service Worker 与页面文件 | `crates/ai-intervention-agent/tests/s1b_service_worker.rs` |
| 静态应答的规则，对照录制的应答 | `crates/ai-intervention-agent/tests/vectors_assets_http.rs` |
| Service Worker 常量 | `tests/test_sw_static_cache_r21_2.py` |
