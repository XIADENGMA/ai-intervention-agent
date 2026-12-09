# 纯 Rust 重写：计划

分支 `rust-rewrite`，基线提交 `084c664f`（Python 实现，`main`）。本文件是这次重写的计划与验收清单。每个决定的证据记在 [`decisions.tsv`](decisions.tsv)。

## 目标

把 AI Intervention Agent 从 Python 加手写 JS 重写成纯 Rust。范围是用户选定的 B：后端和浏览器前端都用 Rust。成品是一个可执行文件 `ai-intervention-agent`，运行时不需要 Python，网页由编译到 WASM 的 Rust 驱动。

行为不变。HTTP 接口、SSE 事件、MCP 工具、`config.toml`、任务文件、进程协作方式都保持现状。改变的只有实现语言。

状态：Python 后端与手写页面 JS 已经从分支移除。基线保存在标签 `python-oracle-final`，重新录制契约时用它的 worktree（环境变量 `AIIA_ORACLE_ROOT`）。终审记录在 [`audit.md`](audit.md)。用户已通过 `ai-intervention-agent` 签收。工具链 pin 按维护者临时决定保持 `1.100.1`。`main` 上 83 条未提交改动的合并时机见验收备忘，尚未开始移植。

## 边界

| 部分 | 处理 |
| --- | --- |
| Python 后端 `src/ai_intervention_agent/*.py`（约 3.4 万行） | 用 Rust 重写，最后在分支上移除 |
| 浏览器手写 JS `static/js`（约 2.1 万行） | 用 Rust 编译成 WASM 重写，最后移除 |
| CSS、字体、图标、声音、本地化 JSON、Lottie JSON | 原样保留，当数据资源用 |
| HTML 外壳 | Rust 生成，DOM 结构与现有页面一致，所以现有 CSS 不改 |
| 第三方 JS（marked、Prism、MathJax、lottie） | 能换成 Rust crate 的就换，换不了的单独列出并写明原因 |
| WASM 胶水（`wasm-bindgen` 生成的 JS） | 工具生成，不算手写 |
| Service Worker 启动桩 | 浏览器要求 JS 入口。目标是只留一个很短的桩，逻辑用 Rust |
| VS Code 扩展宿主代码（TS） | VS Code 的 API 只有 JS。先原样保留，并验证它能连上 Rust 服务。是否改造由用户另行决定 |
| Python 测试（约 34 万行） | 迁移期当对照。重写后换成 Rust 测试与契约测试 |
| 开发脚本 `scripts/*.py` | 服务于前端资源的脚本（i18n 检查、压缩）先保留。服务于 Python 的脚本随 Python 移除 |

## 完成的判据

每一条都要用当前仓库状态里的证据证明。

1. 分支与 worktree 存在。`main` 仍在 `084c664f`，主工作区的未提交文件没有被改动。
2. `cargo xtask build` 成功，产出 `ai-intervention-agent`。`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace` 通过。
3. 运行时没有 Python。二进制在 `PATH` 里没有 `python` 的环境里完成下面第 4、8 条的会话。
4. MCP。真实 MCP 客户端完成 `initialize`、`tools/list`、`tools/call interactive_feedback`。工具清单（名称、参数 schema、描述）与基线一致。任务被网页或接口回答后，工具返回文字、图片和所选选项。失败时返回重试提示，连续 3 次失败后返回原因。服务器信息资源可读。
5. HTTP 契约。基线的每个路由（`contract/routes.json`）至少有一个黄金场景，覆盖成功与错误路径。场景比对状态码、选定的响应头、规范化后的 JSON。覆盖报告由 `cargo xtask contract coverage` 生成。
6. SSE 契约。`task_changed`、`config_changed`、`log_level_changed`、`oversize_drop`，以及 25 秒静默后的 `heartbeat`，字段与基线一致。
7. 配置。`config.toml` 读写保留注释。环境变量覆盖、热加载、首次运行复制默认模板、各系统的配置目录都与基线一致。任务文件 `data/tasks-<port>.json` 格式不变，Rust 能读 Python 写的文件。
8. 进程协作。两个 MCP 进程共用一个 Web UI。租约、启动锁、无租约后自动退出、旧版本 Web UI 的替换都通过集成测试。
9. 前端。`static/js` 的功能全部由 WASM 页面提供。页面的 DOM 结构与基线一致。关键状态在亮色与暗色、桌面与手机、三种语言下与基线截图一致。交互在真实浏览器里走通：SSE 新任务、标签页、倒计时与自动重发、输入保持延时、草稿、图片粘贴与上传、Markdown 与代码与公式渲染、设置页、通知权限、PWA 清单与 Service Worker、语言切换。
10. 收尾。Python 后端与手写 JS 源码从分支移除。构建、CI、文档、打包说明已更新。VS Code 扩展能连上 Rust 服务。
11. 记录。`decisions.tsv` 与本文档提交在分支里。异厂商模型审阅过记录。通过 `ai-intervention-agent` 请求用户签收。

## 技术选型

每一项都已决定。证据在 [`decisions.tsv`](decisions.tsv) 与各模块的决策表（`decisions/`）。

| 领域 | Python 现状 | Rust 选择 | 状态 |
| --- | --- | --- | --- |
| 异步运行时 | 线程 | `tokio` | 定 |
| HTTP 与 SSE | Flask、flask-cors、flask-compress | `axum` 0.8、`tower`。CORS 与响应头自写，对齐基线的字节。静态文件按 `Accept-Encoding` 选预压缩的 `.br`、`.gz` 副本。动态响应不压缩（基线用 flask-compress，已知差异，见 `decisions/vscode-connect.tsv` 的 `compress-not-ported`） | 定 |
| MCP 服务 | FastMCP、`mcp` | 自写 stdio JSON-RPC（`mcp/rpc.rs`）。`rmcp` 3 只在测试里当真实客户端。原因：基线对畸形或乱序输入的回答，`rmcp` 的服务循环复刻不了 | 定 |
| HTTP 客户端 | httpx | `reqwest` 0.13（rustls） | 定 |
| 序列化 | pydantic | `serde`、`serde_json`。pydantic 的报错文字在 `mcp/pyerror.rs` 复刻 | 定 |
| TOML | tomlkit | `toml_edit` 0.25（保留注释） | 定 |
| 日志 | loguru | `tracing`、`tracing-log`、`tracing-subscriber` | 定 |
| 路径与配置目录 | platformdirs | 自写（`config/paths.rs`），沿用 Python 的安装位置规则，现有用户的配置不会挪地方 | 定 |
| 系统信息 | psutil | `nix`（`getrusage`），线程数与文件描述符读 `/proc` | 定 |
| mDNS | zeroconf | `mdns-sd` 0.22 | 定 |
| 系统通知 | plyer | `notify-rust` 4 | 定 |
| OpenAPI 文档 | flasgger | 不再提供在线文档。`/apidocs` 返回固定的回退页，路由契约在 `contract/` | 定 |
| 静态资源 | Flask 静态路由、预压缩 `.br` `.gz` | `rust-embed` 8 嵌入，预压缩副本随文件保存。WASM 页面的预压缩由 `cargo xtask build-ui` 做 | 定 |
| 前端框架 | 手写 JS | `leptos` 0.8（CSR）。构建用 `cargo xtask build-ui`（cargo、`wasm-bindgen`、`wasm-opt`），不用 `trunk`，因为服务端要给页面加 CSP nonce 与 `?v=` 哈希 | 定 |
| Markdown | marked | 页面继续用随包的 `marked.js` 当解析器。清理、链接、数学占位等步骤在 Rust（`aiia-ui-render`）。主机构建与测试用 `comrak`。原因：把 `comrak` 编进 WASM 多 106 KB（brotli），超出 430 KB 预算 | 定 |
| 代码高亮 | Prism | Prism 保留，按需加载 | 定 |
| 数学公式 | MathJax | MathJax 保留，按需加载 | 定 |
| Lottie 动画 | lottie-web | 自写 Canvas2D 渲染器（`aiia-ui-lottie`），只画五个动画文件用到的特性。`cargo xtask lottie-scan` 保证文件没有超出范围 | 定 |

前端框架选 Leptos 的理由：它直接生成 DOM，不需要虚拟 DOM，所以能复刻现有 DOM 结构，现有 CSS 不用改。信号模型适合倒计时、SSE 更新、草稿这类独立状态。

## 仓库结构

```
Cargo.toml                workspace，所有依赖版本集中在 [workspace.dependencies]
rust-toolchain.toml
crates/
  aiia-types/             前后端共用的类型：任务、接口请求与响应、SSE 事件
  ai-intervention-agent/  可执行文件加库：配置、队列、安全、Web、通知、MCP、进程协作
  aiia-ui/                Leptos 前端，编译到 wasm32
  aiia-ui-core/           页面的纯逻辑，在主机上测试
  aiia-ui-web/            浏览器接口层（web-sys）
  aiia-ui-render/         Markdown 管线
  aiia-ui-lottie/         Lottie 渲染器
  aiia-contract/          契约场景的执行与比对
xtask/                    build、build-ui、size-gate、size-report、lottie-scan、e2e、contract
contract/                 契约：场景、黄金响应、路由清单、向量
tools/                    golden（Python 录制器，跑基线标签）、browser 与 ui-dev（真实浏览器取证）、
                          cutover（切换清单与检查）、vscode-connect、lottie-parity
src/ai_intervention_agent/  只剩数据资源：static、icons、sounds、templates，由二进制嵌入
docs/rust-rewrite/        计划、决策记录、各模块说明、终审记录
```

共用类型 crate 是纯 Rust 的收益：服务端与页面用同一份类型，接口形状不会漂移。

## 验证办法

基线是 Python 实现。办法是先录制，再比对。

1. 录制器（`tools/golden/`，Python）在进程内用 Flask 测试客户端执行场景文件，保存规范化后的响应。时间戳、任务 ID、端口、版本号、路径换成占位符。Python 后端移除后，录制器跑基线标签的 worktree。
2. 比对器（`xtask`，Rust）在进程内用 `tower` 对 axum 路由执行同一批场景，规范化后与黄金响应逐项比较。
3. 场景是声明式 JSON，录制器与比对器读同一份。
4. 纯逻辑模块（状态机、校验、文本安全、配置合并）从现有 Python 测试里挑用例，改写成 Rust 单元测试，期望值来自 Python 的实际输出。
5. 进程级行为（MCP 会话、租约、启动锁）用集成测试，起真实进程。
6. 前端用真实浏览器对照新旧页面。DOM 快照比对结构，截图比对外观，脚本驱动交互。

录制出的黄金文件是迁移后的回归防线，Python 删除后仍然保留。

## 阶段与顺序

风险最大的未知项先做。每个阶段结束时有可检查的状态。

1. **地基。** worktree、工具链、计划文档、工作区骨架、路由清单、录制与比对工具。出口：`cargo check --workspace` 通过，`contract/routes.json` 由基线生成。
2. **骨架贯通。** Rust 的 MCP 服务、Web 服务、最小 WASM 页面连成一条线：MCP 创建任务，页面显示并提交，MCP 收到回答。这一步同时验证 `axum` SSE、WASM 构建、静态资源嵌入。MCP 服务端试过 `rmcp`，最后改成自写，见技术选型。出口：真实 MCP 客户端走通。
3. **后端移植。** 按模块移植，每个模块由黄金场景与移植的单元测试把关。可并行，每个并行任务一个 worktree。
4. **前端移植。** 按功能块移植，每块由 DOM 与截图比对把关。
5. **进程协作与发布形态。** 租约、启动锁、mDNS、打包。
6. **切换。** 契约全绿后移除 Python 与手写 JS，更新构建、CI、文档。
7. **终审。** 对照上面的判据逐条取证，异厂商模型审阅记录，请求用户签收。

## 风险

- **Lottie。** 没有成熟的纯 Rust 浏览器渲染器。`velato` 需要 WebGPU，`dotlottie-rs` 与 `rlottie` 依赖 C++。先看五个动画文件实际用了哪些特性，再决定自写子集渲染器还是保留第三方库。结果：五个文件都是静态的形状图层，自写了子集渲染器。
- **前端体量。** 手写 JS 约 2.1 万行，而且一部分行为只在真实浏览器里出现（Electron 里 Service Worker 通知不显示等）。每块都要真实浏览器取证。结果：页面 419,727 字节（brotli，Rust 1.100.1，macOS arm64；Linux 容器里是 418,842；用 1.94.0 编是 426,206，那是加上加载失败屏之前的数字），预算 430,000，由 `cargo xtask size-gate` 把关。
- **契约细节。** Python 测试有 2.38 万个用例，很多锁定了边角行为。录制器要覆盖这些边角，缺口记在 `decisions.tsv`。
- **`rmcp` 3 的接口。** 版本新于已知资料，先小实验再依赖。结果：服务端不用它，它只当测试里的真实客户端。
- **跨平台。** 通知、进程分离、文件锁在 macOS、Linux、Windows 上各不同。基线代码里的平台分支要逐个对应。

## 工作规则

沿用仓库 `TODO.md`：临时文件放 `/private/tmp`，删除未跟踪文件时移到 `~/.Trash`，已跟踪文件用 `git rm`，每次更新先测试验证再落地，不自行升级版本号。
