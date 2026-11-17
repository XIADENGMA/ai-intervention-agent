# 故障排查（Troubleshooting）

> English: [`troubleshooting.md`](troubleshooting.md)

按症状 → 原因 → 修复整理的常见运行时问题。渠道与升级见
[`SUPPORT.zh-CN.md`](../.github/SUPPORT.zh-CN.md)。

> 在 `config.toml` 设 `web_ui.log_level = "DEBUG"`（或环境变量
> `AI_INTERVENTION_AGENT_LOG_LEVEL=DEBUG`，优先于文件），重启 MCP 服务端；
> VS Code 里把 `ai-intervention-agent.logLevel` 设为 `debug`。复现一次，
> 复制 stderr / Output 最后 20–30 行。

**按领域：** Web UI → §1、3、5、7、8、19、21 · VS Code 扩展 → §2、15 ·
通知 → §4、8 · MCP 客户端 → §16、20 · 配置 → §6、17、18、19（详见
[`configuration.zh-CN.md`](configuration.zh-CN.md)）· 安装 / CI → §9、10 ·
发布 → §12 · 性能 → §15（[`performance.zh-CN.md`](performance.zh-CN.md)）·
监控字段 → §13（[`observability/README.md`](observability/README.md)）。

## 1. Web UI 启动失败（端口被占用）

**症状**：没有问题弹出（工具几秒内返回）；MCP 日志出现
`端口 127.0.0.1:8080 已被占用（health-check 未识别为本服务）`（`port_in_use`），
或 Web UI 日志 `Address already in use` / `Errno 48`；浏览器打不开
`http://127.0.0.1:8080`。

**原因**：`8080`（`web_ui.port`）被占，或有程序对 `GET /api/health` 回 200
但不是 `{"status": "ok"}`（常见是前端 dev server）。日志会写清回应方。若日志说
端口上的 Web UI 与当前 MCP 版本不一致，停掉残留或换端口。连续失败的前两次，AI 会收到「请再调用一次」的提示；
从连续第三次失败起，agent 说明失败并停止空转。修好后让 agent 再调 `interactive_feedback`。

**症状**（`process_exited`）：`Web 服务进程启动后退出了（退出码 N），没有开始监听端口 8080。原因写在它的日志里：…/logs/web_ui.log`。
看 `web_ui.log`。仅慢启动、未退出时，15 秒后仍以 `Web 服务启动超时 (15秒)` 结束。

**修复**：

```bash
# A: 临时（改完后重启 IDE）
export AI_INTERVENTION_AGENT_WEB_UI_PORT=8181

# B: 永久：
ai-intervention-agent --print-config      # JSON 里的 config_file_path
uvx ai-intervention-agent --print-config  # uvx 同样适用
# 然后编辑 config.toml：
#   [web_ui]
#   port = 8181

# C: 腾出端口
pkill -f ai-intervention-agent || true
lsof -nP -iTCP:8080 -sTCP:LISTEN
```

改端口后同步 VS Code 的 `ai-intervention-agent.serverUrl`（如
`http://localhost:8181`）。环境变量见
[`configuration.zh-CN.md`](configuration.zh-CN.md#环境变量覆盖)。

## 2. VS Code 面板空白 / 一直 "Loading..."

**症状**：活动栏面板空白或转圈。

**原因 / 修复**：

- **`serverUrl` 不对**：与真实 Web UI 一致；浏览器也打不开就看 §1。
- **MCP 未启动**：先调一次 MCP 工具（如 `interactive_feedback`）。事件流
  最长每 5 秒重连，连上即读任务，Web UI 起来后大约 5 秒内渲染。
- **脚本未就绪**：Output → "AI Intervention Agent"。正常：`event=webview.ready`。
  可见 2.5 秒仍未就绪：`event=webview.ready_timeout`（`WARN`）。用
  **Developer: Open Webview Developer Tools** 看 CSP / 加载错误。
- **防火墙**：只有把 `network_security.bind_interface` 设为非 `127.0.0.1` 后，
  才能把 `serverUrl` 指到局域网 IP。

## 3. AI 调用了 `interactive_feedback` 后 Web UI 没有出现提问

**症状**：AI 在等，Web UI 上没有提问。

**修复**：

1. 刷新一次（漏掉 SSE；v1.5+ 用 [`Last-Event-ID`][sse] 重放）。
2. `curl http://127.0.0.1:8080/api/tasks`：服务端有则浏览器硬刷新。
3. MCP 日志：端口被占或外来 `/api/health` → §1；残留 Web UI 版本不一致 → 停掉或换端口。

[sse]: https://html.spec.whatwg.org/multipage/server-sent-events.html#concept-event-stream-last-event-id

## 4. 通知没响（Web / 声音 / 系统 / Bark）

| 渠道              | 原因                                   | 修复 |
| ----------------- | -------------------------------------- | ---- |
| **Web**           | 标签在后台或权限被阻止                   | 开着 **自动申请通知权限**（默认）时，首次点击时允许；或打开 设置 → 通知，点 **测试通知**。展开 **通知检测**：**通知权限** 若为 `已拒绝，请在浏览器的网站设置里允许`，请在浏览器里允许这个网站。Safari：系统设置 → 通知 → Safari。 |
| **声音**          | `notification.sound_mute = true` 或音量 0 | 设置 → 通知 → **声音与震动**：关掉 **静音**，调高 **音量**。iOS 每个会话至少要在前台打开一次页面。 |
| **系统（plyer）** | `system_enabled = false`（默认）       | 设 `system_enabled = true`。macOS 上这个渠道还需要 `pyobjus`（不随包安装）；没装时渠道会被跳过，日志里有说明。VS Code 扩展通过 `macos_native_enabled = true` 显示它自己的 macOS 横幅。Linux：`libnotify`；Windows：Toast。 |
| **Bark**          | key 错、不可达、loopback（`localhost` / `127.x.x.x` / `::1` 或 `0.0.0.0` / `::`） | `curl -v "$BARK_URL/$DEVICE_KEY/test"`。设 `bark_action = "url"` 与 `bark_url_template = "{base_url}/?task_id={task_id}"`。把 LAN 建议写入 `web_ui.external_base_url`。见 [`configuration.zh-CN.md`](configuration.zh-CN.md)。 |

Bark 直接发往 `bark_url`，不读 `HTTP_PROXY`、`HTTPS_PROXY`、`ALL_PROXY`。若在设了代理变量的终端里 `curl -v "$BARK_URL/$DEVICE_KEY/test"` 能通、推送却始终没到，说明推送未走代理。只能经代理访问外网时，在应用之下路由（VPN / TUN），或把 `bark_url` 指向网络能直连的服务器。

## 5. mDNS（`ai.local`）局域网解析不出来

**症状**：手机打不开 `http://ai.local:8080`，`http://<电脑 IP>:8080` 可以。

**原因**：`network_security.bind_interface` 须为局域网 IP 或 `0.0.0.0`，不能是
`127.0.0.1`（`bind_interface` 在 `[network_security]`；`web_ui.host` 不决定监听地址）。
休眠或屏蔽组播的 Wi‑Fi 会掉记录；`bind_interface = "0.0.0.0"` 时可用设置页 IP / 二维码。

## 6. 「用编辑器打开配置文件」没反应，或打开了不对的程序

**症状**：**用编辑器打开配置文件** 变灰、报错，或打开了不对的程序。

**原因**：`/api/system/open-config-file` 要求 (1) 在运行服务的这台电脑上，或带有
`network_security.api_token`（没有时，远程页面显示
`出于安全考虑，只有在运行服务的这台电脑上才能用编辑器打开。`）；(2) 只能打开当前配置与
`config.toml.default`；(3) 编辑器按这个顺序选：请求里的 `editor`（设置页不发）→
`AI_INTERVENTION_AGENT_OPEN_WITH` → `PATH` 上第一个
`cursor` / `code` / `code-insiders` / `windsurf` / `zed` / `subl` / `mate` /
`webstorm` / `pycharm` / `idea` → 系统默认程序。都找不到时，页面显示
`没有找到支持的编辑器（Cursor、VS Code、Sublime 等）。请安装其中一个，并把它的命令行工具加入 PATH。`

**修复**：

```bash
which cursor code
export AI_INTERVENTION_AGENT_OPEN_WITH=cursor
# 重启 MCP 服务端
```

## 7. PWA "安装" / "添加到主屏幕" 不出现

**症状**：浏览器不提示安装。

**原因**：须 HTTPS 或 `localhost`；纯 `http://192.168.x.y:8080` 不会触发。
`curl http://127.0.0.1:8080/manifest.webmanifest` 应含 `start_url`、`icons`、
`display: standalone`。iOS：分享 → 添加到主屏幕。图标旧：删快捷方式再加；
`curl -s http://127.0.0.1:8080/ | grep -A2 apple-touch-icon` 核对。

## 8. 点 Bark 推送，打开的是 Bark 而不是这个页面

**症状**：推送到了，点开后进入 Bark，没有进入本页面。

**原因**：推送里没有链接（回环地址会被去掉），或者 **点击推送后** 选的是 **什么都不做**（`bark_action = "none"`，默认值）。只有选 **打开链接**（`bark_action = "url"`）才会打开页面。

**修复**：

1. 打开 设置 → 通知 → Bark 推送（iPhone）→ **更多选项** → **服务器与点击**。**手机能否打开本页面** 会显示下面几种提示之一：

`手机点击推送后可以打开本页面（<url>）。`

`推送里的链接指向这台电脑（<url>）…`

`没有找到手机能访问的地址…`

`把下面的局域网地址填到 web_ui.external_base_url…`

`没有找到可用的局域网地址…`

点 **复制局域网地址**，粘贴到 `web_ui.external_base_url`，保存后重试。
2. 可选：`curl http://127.0.0.1:<端口>/api/system/network-base-url-status`
  （`recommendation`：`ok` / `configure_external_base_url` / `bind_lan_interface`）。

`0.0.0.0` 不能作为 `external_base_url`（绑定通配符，手机不可达）。

## 9. 本地 CI Gate 挂了，但 GitHub Actions 是绿的（或反过来）

**症状**：`uv run python scripts/ci_gate.py` 与 CI 结果不一致。

**原因 / 修复**：

- `make install`（即 `uv sync --frozen --all-groups`）让环境对齐锁文件；CI 同样用 `--frozen`。
- Node：CI 为 v24。运行 `fnm exec --using v24.14.0 -- npm run vscode:check`。
- 时区：`TZ=UTC uv run pytest tests/test_i18n_relative_time_thresholds.py`。

否则带 `[ci]` 前缀开 [bug report][bug]。

[bug]: https://github.com/xiadengma/ai-intervention-agent/issues/new?template=bug_report.yml

## 10. 每个 PR 上的 `Dependency Review` 检查都报 "not supported on this repository"

**症状**：日志含 `Dependency review is not supported on this repository.`

**原因**：Dependency graph 未开（私有库、fork 常见）。

**修复**（owner）：设置 → Code security → 打开 **Dependency graph**；重跑 job。
验证：`gh api repos/<owner>/<repo>/vulnerability-alerts -i`（204 为开）。红灯仅是基础设施，不代表 PR 依赖有问题。

## 11. Cursor 报 "Extension host terminated unexpectedly 3 times within the last 5 minutes"

**症状**：横幅在正常使用或 `interactive_feedback` 等待期间出现。

**原因**：[Cursor 已知问题][cursor-ext-host]；MCP 面板一直绿则多为其他扩展。
`interactive_feedback` 忽略调用方传入的 `timeout` / `timeout_seconds`。

**修复**：**Developer: Restart Extension Host**；升级 Cursor；MCP 日志里异常的
`处理通知事件失败`（`ERROR` 行）→ [issue][bug]。仅在等待时复发：保持 Web UI / 面板前台，在
`frontend_countdown` 内回复。`extensionHost crashed with code 9` → §14。

[cursor-ext-host]: https://forum.cursor.com/t/how-to-recover-from-extension-host-terminated-unexpectedly-3-times/148772

## 12. Open VSX 发布步骤失败（`displayName` 不一致 / 锁定的 `ovsx` 升级）

**症状**：Open VSX job 报错，如 `Display name in extension.vsixmanifest and package.json does not match.`

**原因**：`ovsx publish` 用未展开的 NLS 占位符对比 VSIX manifest。仓库已把 `displayName` 写成字面量，
只有有人又改回 `%displayName%` 时才会再报错。`release.yml` 里两行 CLI 版本须一致。

**修复**：

```diff
- "displayName": "%displayName%",
+ "displayName": "AI Intervention Agent",
```

```yaml
npx --yes ovsx@0.10.9 verify-pat xiadengma -p "$OVSX_TOKEN"
npx --yes ovsx@0.10.9 publish -p "$OVSX_TOKEN" vsix/*.vsix
```

升级：`npm run vscode:package`，新版本 `verify-pat` 试跑，两行同步 bump，CI 禁止
`ovsx@latest`。见 [`CHANGELOG.md`](../CHANGELOG.md)、[`release-recovery.zh-CN.md`](release-recovery.zh-CN.md)。

## 13. 后端 `/api/system/*` 的 JSON 字段在脚本里像空的

> 消费这些端点的应用内面板已移除。CI、Prometheus、探针和 `curl` 仍依赖这些字段名。

**症状**：`curl /api/system/recent-logs | jq '.logs'` 打印 `null`（列表在 `.entries` 下面）；`curl /api/system/health | jq '.checks.notification.status'` 打印 `null`（通知这一项的检查结果叫 `ok`，不叫 `status`）。

**原因**：HTTP 200 有 JSON，但消费者读了错误的字段名。

**修复**：`curl -s http://localhost:8080/api/system/<endpoint> | jq`，对照顶层键名；
在自有测试里 pin 字段。见 [`observability/README.md`](observability/README.md)。

## 14. 日志里出现 `extensionHost crashed with code 9 and reason 'killed'`

**症状**：宿主以 code 9 重启；本扩展此前无报错。

**原因**：`SIGKILL`（jetsam、端口耗尽；见 [VS Code 类问题][vscode-326338]）或 `kill -9`。

**修复**（macOS）：

```bash
/usr/bin/log show --last 30m \
  --predicate 'eventMessage CONTAINS "FATAL exception" OR eventMessage CONTAINS "exiting with signal 9"' \
  | grep -iE "code helper|cursor helper"
ls -lt /Library/Logs/DiagnosticReports/JetsamEvent-*.ips | head
```

`cursor --disable-extensions` 重试。输出 → AI Intervention Agent：`sse.buffer_overflow`
是 1 MiB SSE 上限的有意行为。仍复现 → [issue][bug] 附 Jetsam 行。

[vscode-326338]: https://github.com/microsoft/vscode/issues/326338

## 15. 侧边栏面板打开或重新加载很慢

**症状**：加载骨架久，或长代码块慢。

**原因**：冷启动 webview（Cursor 约 1 s）在编辑器侧；扩展 HTML 到就绪约 60–90 ms；
再次显示约 55 ms（`ai-intervention-agent.webview.retainContextWhenHidden` 约 25 ms）。
长代码块首次高亮在服务端。详见 [`performance.zh-CN.md`](performance.zh-CN.md)。

**修复**：Output 里对比 `event=webview.ready`；webview 控制台看 CSP；
可选 `AIIA_WEBVIEW_BENCH_OUTPUT=/tmp/aiia-webview.ndjson` +
`npm run vscode:webview-bench`。计 Markdown：
`curl -s -o /dev/null -w '%{time_total}\n' http://localhost:8080/api/config`。

## 16. Cursor 把服务器标成 "Needs Authentication"，或工具列表里多出一个 `mcp_auth`

**症状**：**Needs Authentication** 或多出 `mcp_auth`。

**原因**：本服务走 stdio（`uvx ai-intervention-agent`）；Cursor 注入 `mcp_auth`，
错误文本含 `unauthorized` 或 `401` 就标需认证（例如 Web UI 端口上别的程序）。

**修复**：MCP 日志或 `~/Library/Application Support/Cursor/logs/.../mcp-server-user-*.log`
搜 `401` / `unauthorized` → §1；**Developer: Reload Window**。Web UI「访问被拒绝」另查
`network_security.allowed_networks`、`blocked_ips`。

## 17. 提示词里的本地图片被替换成说明，或显示为破图

**症状**：`![shot](path)` 变说明或破图。

**原因**：MCP 内联允许的图片；说明含 `outside the allowed folders`、`file not found` 等。
仅破图：`https:` / `data:`（CSP）、`local_image_dirs = []`、Web UI 重启（图片在内存）。
限制见 [`configuration.zh-CN.md`](configuration.zh-CN.md)。

**修复**：MCP 日志 `本地图片`；
`curl -s -o /dev/null -w '%{http_code}\n' http://localhost:8080/api/tasks/<task_id>/images/0`；
无工作区时设 `local_image_dirs = ["auto", "~/work"]`。

## 18. MCP 服务端每次启动都记录 `WARNING`：`event=server.boot`

**症状**：`event=server.boot version=… transport=stdio …` 级别 `WARNING`。

**原因**：默认 `WARNING` 下的故意横幅。报 bug 请附上。设 `web_ui.log_level = "ERROR"` 并重启 MCP 服务端后会隐藏（日志级别只在启动时读取）。

## 19. Web UI 里的按钮没反应，浏览器里看到 `403 cross_origin_write_blocked`

**症状**：写入失败 `cross_origin_write_blocked`；日志 `拒绝跨源写请求` 带 `Origin` / `Host` / `Sec-Fetch-Site`（反向代理或自定义主机）。

**原因**：改状态的请求须同源或允许的来源；纯 HTTP nginx 改写 `Host` 会失配。规则见 [`configuration.zh-CN.md`](configuration.zh-CN.md)。

**修复**：

1. `web_ui.external_base_url` 设为浏览器里输入的地址；重启 MCP。
2. nginx：`proxy_set_header Host $http_host;`，主机名写入 `network_security.trusted_hosts`。

另见 [`deployment.zh-CN.md`](deployment.zh-CN.md)。

## 20. 调用在大约两分钟后以 `MCP error -32001: Request timed out` 结束

**症状**：约 120 秒（Cursor IDE）或约 60 秒（CLI agent）；问题可能仍在页面。

**原因**：客户端空闲超时。客户端调用时带了 progress token 的话，服务器每 20 秒发 progress（`Waiting for human feedback (N s)`）。
1.9.0 之前的版本不发 progress。CLI agent 固定 60 秒、不重置。后端下限与 `frontend_countdown`：
[`configuration.zh-CN.md`](configuration.zh-CN.md#feedback反馈超时)。

**修复**：尽快回答、面板打开时降低 `frontend_countdown`、或调大客户端超时。
日志 `等待任务完成:` 显示服务端上限（默认倒计时 240 秒时是 `超时: 280秒`）；约 120 秒失败而上限更大 → 客户端超时。

## 21. 有问题在等回答时 Web UI 页面不响应了，MCP 日志写着 `Web UI 没有响应`

**症状**：`ERR_CONNECTION_REFUSED` 后恢复；日志如
`Web UI 没有响应（连续 3 次连接被拒绝），任务 <task_id> 仍在等待，正在重新启动（第 1/3 次）`。

**原因**：等待时 Web UI 退出（多窗口共 `web_ui.port`、`kill`、崩溃）。最多重启 3 次；
任务从包目录下的 `data/tasks-<端口>.json` 恢复。失败见 `重新启动 Web UI 失败`（常见 §1）。

**修复**：一般等待后刷新；否则 `lsof -nP -iTCP:8080 -sTCP:LISTEN`（你的 `web_ui.port`）。

## 还是没解决？

1. [`SUPPORT.zh-CN.md`](../.github/SUPPORT.zh-CN.md)
2. 安全相关：[`SECURITY.zh-CN.md`](../.github/SECURITY.zh-CN.md)（勿开公开 issue）
3. [GitHub Discussion][disc]

[disc]: https://github.com/xiadengma/ai-intervention-agent/discussions
