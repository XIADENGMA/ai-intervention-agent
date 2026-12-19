# 故障排查（Troubleshooting）

> English: [`troubleshooting.md`](troubleshooting.md)

这一页列出常见的运行时问题，每一项给出症状、原因和修复。
支持渠道与升级见 [`SUPPORT.zh-CN.md`](../.github/SUPPORT.zh-CN.md)。

> 要看更详细的日志：在 `config.toml` 里设 `web_ui.log_level = "DEBUG"`，或设环境变量
> `AI_INTERVENTION_AGENT_LOG_LEVEL=DEBUG`（环境变量优先于文件），然后重启 MCP 服务端。
> 在 VS Code 里，把 `ai-intervention-agent.logLevel` 设为 `debug`。
> 把问题复现一次，复制 stderr 或输出面板的最后 20–30 行。

**按领域：** Web UI → §1、3、5、7、8、19、21、22、24 · VS Code 扩展 → §2、11、14、15、22 ·
通知 → §4、8 · MCP 客户端 → §16、20 · 配置 → §6、17、18、19、23、24（详见
[`configuration.zh-CN.md`](configuration.zh-CN.md)）· 安装 / CI → §9、10、26 ·
发布 → §12 · 性能 → §15（[`performance.zh-CN.md`](performance.zh-CN.md)）·
监控字段 → §13（[`observability/README.md`](observability/README.md)）。

## 1. Web UI 启动失败（端口被占用）

**症状**：没有提问弹出，工具几秒内就返回了。MCP 日志里有
`端口 127.0.0.1:8080 已被占用（health-check 未识别为本服务）。`（`port_in_use`），
或者 Web UI 日志里有 `Address already in use` 和 `Port 8080 is in use by another program`。浏览器打不开
`http://127.0.0.1:8080`。

**原因**：`8080`（`web_ui.port`）被占，或者有程序对 `GET /api/health` 回了 200，
但内容不是 `{"status": "ok"}`。前端 dev server 常常这样。日志会写清是谁在回应。
连续失败的前两次，AI 会收到重调提示，让它再调用一次；
从连续第三次失败起，agent 说明失败并停止空转。修好后让 agent 再调 `interactive_feedback`。

端口上已有另一个版本的 Web UI 不算失败。它比 MCP 服务的版本旧、在本机
（`network_security.bind_interface` 是回环地址、`0.0.0.0` 或 `::`）、而且没有任何任务
（没有在等的、在显示的，也没有刚回答完的）时，MCP 服务会停掉它，再起一个自己这个版本的；
日志里会写 `…停掉它，换成当前版本`。你手动启动的 Web UI 也算。每个 MCP 进程对同一个端口最多
这样换一次。要关掉这个行为，设置 `web_ui.replace_older_web_ui = false`。
其余情况下 MCP 服务会继续使用它，并记一次 `WARNING`（新版本的功能可能还没生效）：它比自己新、
读不出版本号、在另一台电脑上或只绑定了某一个局域网地址、还有任务（`WARNING` 里会写明一空闲就换）、
拒绝停止，或者 `web_ui.replace_older_web_ui` 是 `false` 时的任何旧版。要手动换成当前版本，请停掉旧的
Web UI 进程，或把 `web_ui.port` 换成别的端口。

**Web UI 会活多久**：MCP 服务拉起的 Web UI，只要还有一个 MCP 进程在用它就一直在。每个 MCP
进程每 10 秒向它续一次租约，退出时把租约还回去。最后一个 MCP 进程退出时，Web UI 随之退出。
没人续的租约 30 秒后结束，最后一个租约结束 10 秒后 Web UI 退出：对最后一个 MCP 进程执行
`kill -9` 后，大约 40 秒内 Web UI 就没了。在 macOS 和 Linux 上，关掉一个 IDE 窗口不会停掉
另一个窗口还在用的 Web UI。你手动启动的 Web UI 不会自己退出，没有租约功能的旧版本启动的
Web UI 也不会：这两种要自己停。没有租约功能的旧版本 MCP 进程不会续租，所以只剩这样的进程
还在用的 Web UI，可能在最后一个新版进程结束时退出。升级后请重载每个 IDE 窗口。

**症状**（`process_exited`）：`Web 服务进程启动后退出了（退出码 N），没有开始监听端口 8080。原因写在它的日志里：…/logs/web_ui.log`。
请看 `web_ui.log`。进程启动得慢但没有退出时，15 秒后仍会以 `Web 服务启动超时 (15秒)` 失败。

**修复**：

```bash
# A: 临时（改完后重启 IDE）
export AI_INTERVENTION_AGENT_WEB_UI_PORT=8181

# B: 永久：
ai-intervention-agent --print-config      # JSON 里的 config_file_path
# 然后编辑 config.toml：
#   [web_ui]
#   port = 8181

# C: 腾出端口
pkill -f ai-intervention-agent || true   # 停掉 MCP 进程；它们的 Web UI 会自己退出
lsof -nP -iTCP:8080 -sTCP:LISTEN         # 一分钟后仍在监听的进程：手动停掉
```

改端口后同步 VS Code 的 `ai-intervention-agent.serverUrl`（如
`http://localhost:8181`）。环境变量见
[`configuration.zh-CN.md`](configuration.zh-CN.md#环境变量覆盖)。

## 2. VS Code 面板空白 / 一直 "Loading..."

**症状**：活动栏面板空白或转圈。

**原因和修复**：

- **`serverUrl` 不对**：把它设成真实的 Web UI 地址。浏览器也打不开这个地址的话，看 §1。
- **Web UI 还没启动**：MCP 服务在第一次调用 `interactive_feedback` 时才启动
  Web UI，让 AI 调一次。事件流最长每 5 秒重连，连上即读任务，所以 Web UI 起来后大约 5 秒内渲染。
- **面板脚本没有就绪**：打开输出面板，选 "AI Intervention Agent"。正常启动会记录
  `event=webview.ready`。面板可见 2.5 秒仍没有这一行时，日志里有
  `event=webview.ready_timeout`（`WARN`）。运行 **Developer: Open Webview Developer Tools**
  查看 CSP 和加载错误。
- **服务只监听回环地址**：只有把 `network_security.bind_interface` 设成不是 `127.0.0.1`
  （默认值）的地址后，才能把 `serverUrl` 指到局域网 IP。这时 Web UI 会向每个不在本机的客户端
  要 token，而面板发不了 token。请在 `serverUrl` 里用本机的地址（§24）。

## 3. AI 调用了 `interactive_feedback` 后 Web UI 没有出现提问

**症状**：AI 在等，Web UI 上却没有提问。

**修复**：

1. 刷新一次页面。页面可能在网络短暂中断时漏掉了 SSE 事件。从 v1.5 起，服务端会按
   [`Last-Event-ID`][sse] 重放漏掉的事件。
2. 运行 `curl http://127.0.0.1:8080/api/tasks`。服务端的列表里有这个任务的话，浏览器硬刷新。
3. 看 MCP 日志。端口被占，或有外来程序响应 `/api/health` 的话，见 §1。
   别的版本的 Web UI 占着端口的话，停掉它，或换一个端口。

[sse]: https://html.spec.whatwg.org/multipage/server-sent-events.html#concept-event-stream-last-event-id

## 4. 通知没响（Web / 声音 / 系统 / Bark）

| 渠道              | 原因                                   | 修复 |
| ----------------- | -------------------------------------- | ---- |
| **Web**           | 标签在后台或权限被阻止                   | 开着 **自动申请通知权限**（默认）时，首次点击时允许；或打开 设置 → 通知，点 **测试通知**。展开 **通知检测**：**通知权限** 若为 `已拒绝，请在浏览器的网站设置里允许`，请在浏览器里允许这个网站。Safari：系统设置 → 通知 → Safari。 |
| **声音**          | `notification.sound_mute = true` 或音量 0 | 设置 → 通知 → **声音与震动**：关掉 **静音**，调高 **音量**。在你点击、按键或轻触页面之前，浏览器会一直锁住声音。在 iOS 上，别的应用占用过音频后，要再轻触一次。 |
| **系统**          | `system_enabled = false`（默认）       | 设 `system_enabled = true`。这个渠道用操作系统的通知服务（Linux 上是 D-Bus 会话总线上的服务，Windows 上是 Toast，macOS 上是通知中心）。系统拒绝一条通知时，日志里有一行 `ERROR`：`system notification failed; the channel is off`，之后这个渠道一直关着，直到下次启动。在 macOS 上，代理以 **终端**（Terminal）的名义发送横幅。如果你还没有决定是否允许“终端”发送通知，这台 Mac 上第一条以终端名义发出的横幅会让 macOS 问一次。在 macOS 27.2.1 上，这第一条横幅没有出现在屏幕上，macOS 把它记进了通知中心的历史。如果一直没有横幅，请在 系统设置 → 通知 → 终端 里允许；之后的横幅就会出现。macOS 不会告诉代理它拒绝了某条横幅，所以被拒绝的横幅不会记成失败。VS Code 扩展通过 `macos_native_enabled = true` 显示它自己的 macOS 横幅。 |
| **Bark**          | key 错、不可达、回环地址（`localhost` / `127.x.x.x` / `::1` 或 `0.0.0.0` / `::`） | `curl -v "$BARK_URL/$DEVICE_KEY/test"`。设 `bark_action = "url"` 与 `bark_url_template = "{base_url}/?task_id={task_id}"`。把 LAN 建议写入 `web_ui.external_base_url`。见 [`configuration.zh-CN.md`](configuration.zh-CN.md)。 |

Bark 直接发往 `bark_url`，不读 `HTTP_PROXY`、`HTTPS_PROXY`、`ALL_PROXY`。若在设了代理变量的终端里 `curl -v "$BARK_URL/$DEVICE_KEY/test"` 能通、推送却始终没到，说明推送未走代理。只能经代理访问外网时，在应用之下路由（VPN / TUN），或把 `bark_url` 指向网络能直连的服务器。

## 5. mDNS（`ai.local`）局域网解析不出来

**症状**：手机打不开 `http://ai.local:8080`，但 `http://<电脑 IP>:8080` 可以。

**原因**：`network_security.bind_interface` 必须是局域网 IP 或 `0.0.0.0`，不能是
`127.0.0.1`（`bind_interface` 在 `[network_security]` 下；`web_ui.host` 不决定监听地址）。
换了 Wi‑Fi、插拔网线、IP 变了、电脑睡醒后，程序会在约 10 秒内自己重新发布这条记录（`mdns.auto_refresh`，默认开）：等一会儿再试。电脑这一刻没有可用的局域网地址（Wi‑Fi 关着、DHCP 还没给地址、或者只剩 VPN 和虚拟机的网卡）时，程序什么也不发布，一直等地址出现；它从不发布隧道（比如 Surge 的 TUN）的地址，因为手机连不到。
屏蔽组播的 Wi‑Fi（例如访客网络、酒店网络的客户端隔离）仍然会丢掉它。这时改用 IP 地址打开页面。`bind_interface` 为 `"0.0.0.0"` 时，本机的任何地址都能用，刚换网络得到的新地址也行，因为 Web UI 在每个请求到来时现查网卡地址；`bind_interface` 写的是局域网 IP 时，只有那一个地址能用。手机不在本机，页面会让它用 `network_security.api_token` 登录一次。

## 6. 「用编辑器打开配置文件」没反应，或打开了不对的程序

**症状**：**用编辑器打开配置文件** 变灰、报错，或打开了不对的程序。

**原因**：`/api/system/open-config-file` 有三条规则：

1. 调用方必须在运行服务的这台电脑上，或带有 `network_security.api_token`。
   没有令牌的远程页面显示
   `出于安全考虑，只有在运行服务的这台电脑上才能用编辑器打开。`
2. 文件必须是当前配置或 `config.toml.default`。
3. 编辑器按这个顺序选，用第一个找到的：请求里的 `editor`（设置页不发）→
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

**症状**：Chrome、Edge 或 Safari 不提示安装。

**原因**：浏览器只在 HTTPS 或 `localhost` 下提示安装页面。纯 `http://192.168.x.y:8080` 地址不满足这个条件。

**修复**：

1. 运行 `curl http://127.0.0.1:8080/manifest.webmanifest`。输出里必须有 `start_url`、`icons` 和 `"display": "standalone"`。
2. 在 iOS 上，点分享，再点 **添加到主屏幕**。
3. 图标是旧的：删掉快捷方式，再添加一次。运行 `curl -s http://127.0.0.1:8080/ | grep -A2 apple-touch-icon`，可以看到页面提供的图标。

## 8. 点 Bark 推送，打开的是 Bark 而不是这个页面

**症状**：推送到了，点开后进入 Bark，没有进入本页面。

**原因**：推送里没有链接（回环地址会被去掉），或者 **点击推送后** 选的是 **什么都不做**（`bark_action = "none"`，默认值）。只有选 **打开链接**（`bark_action = "url"`）才会打开页面。

**修复**：

1. 打开 设置 → 通知 → Bark 推送（iPhone）→ **更多选项** → **服务器与点击**。
   **手机能否打开本页面** 一行会显示下面几种提示之一：
   - `手机点击推送后可以打开本页面（<url>）。`
   - `推送里的链接指向这台电脑（<url>）…`
   - `没有找到手机能访问的地址…`
   - `把下面的局域网地址填到 web_ui.external_base_url…`
   - `没有找到可用的局域网地址…`
2. 点 **复制局域网地址**，粘贴到 `web_ui.external_base_url`，保存后重试。
3. 可选：`curl http://127.0.0.1:<端口>/api/system/network-base-url-status`
   （`recommendation`：`ok` / `configure_external_base_url` / `bind_lan_interface`）。

`0.0.0.0` 不能作为 `external_base_url`（绑定通配符，手机不可达）。

## 9. 本地的检查挂了，但 GitHub Actions 是绿的（或反过来）

**症状**：`cargo test --workspace`、`cargo clippy` 或别的检查，结果和 CI 不一致。

**原因和修复**：

- 你的 Rust 工具链和 CI 不同：`rust-toolchain.toml` 固定了一个版本（1.100.1）和 `wasm32-unknown-unknown` 目标，`Cargo.toml` 里的 `rust-version` 是代码接受的最旧版本（1.90）。在仓库里运行 `rustup toolchain install` 取得固定版本。新版本会带来新的 lint，所以升级固定版本是单独的一次改动：先用新版本跑 clippy 和测试。
- 你的依赖和锁文件不一致：给 `cargo` 命令加上 `--locked`，让它原样使用 `Cargo.lock`。Python 工具则运行 `make install`（即 `uv sync --frozen --all-groups`）。CI 同样用 `--frozen`。
- 你的 Node 版本和 CI 不同：CI 用 v24。运行 `fnm exec --using v24.14.0 -- npm run vscode:check`。

都不是这些原因时，开一个 [bug report][bug]，并在标题里加上 `[ci]`。

[bug]: https://github.com/xiadengma/ai-intervention-agent/issues/new?template=bug_report.yml

## 10. 每个 PR 上的 `Dependency Review` 检查都报 "not supported on this repository"

**症状**：日志里有 `Dependency review is not supported on this repository.`

**原因**：仓库关闭了 Dependency graph。fork 常常如此。私有仓库还需要 GitHub Advanced Security。

**修复**（仓库所有者）：打开设置 → Code security，开启 **Dependency graph**，再重跑这个 job。日志里的那一行也带着仓库 `settings/security_analysis` 页面的链接。检查这个设置：运行 `gh api repos/<owner>/<repo>/dependency-graph/sbom --silent`。开着时命令退出码为 0，关着时返回 HTTP 404。这个红灯来自仓库设置，不表示 PR 的依赖有问题。

## 11. Cursor 报 "Extension host terminated unexpectedly 3 times within the last 5 minutes"

**症状**：横幅在正常使用时出现，或在 `interactive_feedback` 等待期间出现。

**原因**：这是 [Cursor 已知问题][cursor-ext-host]，常常与本扩展无关。MCP 面板一直是绿的，说明多半是其他扩展的问题。`interactive_feedback` 忽略调用方传入的 `timeout` 和 `timeout_seconds`。

**修复**：运行 **Developer: Restart Extension Host**，并升级 Cursor。MCP 日志里如果有 `a callback panicked`（一条 `ERROR` 日志），请开 [issue][bug]。只在等待提问时出现：让 Web UI 或面板保持在前台，并在 `frontend_countdown` 结束前回复。`extensionHost crashed with code 9` 见 §14。

[cursor-ext-host]: https://forum.cursor.com/t/how-to-recover-from-extension-host-terminated-unexpectedly-3-times/148772

## 12. Open VSX 发布步骤失败（`displayName` 不一致 / 锁定的 `ovsx` 升级）

**症状**：Open VSX job 报错，如 `Display name in extension.vsixmanifest and package.json does not match.`

**原因**：`ovsx publish` 拿 `package.json` 里没展开的 NLS 占位符去对比 VSIX manifest。仓库已把 `displayName` 写成字面量，所以只有有人把它改回 `%displayName%`，才会再报这个错。`release.yml` 里还有两行固定了 `ovsx` 的版本，这两行必须一致。

**修复**：把 `displayName` 重新写成字面量：

```diff
- "displayName": "%displayName%",
+ "displayName": "AI Intervention Agent",
```

`release.yml` 里固定 `ovsx` 版本的写法：

```yaml
npx --yes ovsx@0.10.9 verify-pat xiadengma -p "$OVSX_TOKEN"
npx --yes ovsx@0.10.9 publish -p "$OVSX_TOKEN" vsix/*.vsix
```

升级 `ovsx`：运行 `npm run vscode:package`，用 `ovsx@<新版本> verify-pat` 检查新版本，把两行 YAML 一起改掉，CI 里不要用 `ovsx@latest`。见 [`CHANGELOG.md`](../CHANGELOG.md) 和 [`release-recovery.zh-CN.md`](release-recovery.zh-CN.md)。

## 13. 后端 `/api/system/*` 的 JSON 字段在脚本里像空的

> 消费这些端点的应用内面板已移除。CI、Prometheus、探针和 `curl` 仍依赖这些字段名。

**症状**：`curl /api/system/recent-logs | jq '.logs'` 打印 `null`（列表在 `.entries` 下面）；`curl /api/system/health | jq '.checks.notification.status'` 打印 `null`（通知这一项的检查结果叫 `ok`，不叫 `status`）。

**原因**：HTTP 200 返回了 JSON，但脚本读错了字段名。

**修复**：运行 `curl -s http://localhost:8080/api/system/<endpoint> | jq`，把顶层键名和脚本读取的字段名对一遍。在你自己的代码里为这些字段名加测试。见 [`observability/README.md`](observability/README.md)。

## 14. 日志里出现 `extensionHost crashed with code 9 and reason 'killed'`

**症状**：宿主以 code 9 重启。这之前本扩展没有报错。

**原因**：系统发了 `SIGKILL`（jetsam 或端口耗尽；见 [VS Code issue 326338][vscode-326338]），或者有人运行了 `kill -9`。

**修复**（macOS）：

```bash
/usr/bin/log show --last 30m \
  --predicate 'eventMessage CONTAINS "FATAL exception" OR eventMessage CONTAINS "exiting with signal 9"' \
  | grep -iE "code helper|cursor helper"
ls -lt /Library/Logs/DiagnosticReports/JetsamEvent-*.ips | head
```

然后用 `cursor --disable-extensions` 重试。打开输出面板，选 **AI Intervention Agent** 频道。出现 `sse.buffer_overflow` 的那一行来自事件流有意设置的 1 MiB 上限，不是宿主被杀。崩溃仍然出现时，开一个 [issue][bug]，附上 Jetsam 的日志行。

[vscode-326338]: https://github.com/microsoft/vscode/issues/326338

## 15. 侧边栏面板打开或重新加载很慢

**症状**：加载骨架停留很久，或带长代码块的提示词渲染得慢。

**原因**：下面的数字是在 Apple 芯片 Mac 上多次热运行的中位数。

- 编辑器创建冷启动的 webview：在 Cursor 里约 1 s。扩展无法缩短它。
- 从设置 HTML 到内容上屏，扩展自己需要：VS Code 约 60 ms，Cursor 约 90 ms。
- 隐藏后再显示侧边栏约 55 ms；开启 `ai-intervention-agent.webview.retainContextWhenHidden`
  后约 25 ms（占用更多内存，默认关闭）。
- 带长代码块的提示词，第一次渲染要多花些时间，因为 webview 要给代码上色。

**修复**：

1. 打开 **Output → AI Intervention Agent**，把 `event=webview.ready` 的时间和你打开面板的时间对比。
   两者之间的空档是编辑器在创建 webview，不是扩展慢。
2. 运行 **Developer: Open Webview Developer Tools**，在控制台里看有没有 CSP（内容安全策略）报错。
3. 想看数字：开启探针启动编辑器，把侧边栏隐藏再显示几次，再在本仓库的检出目录里汇总文件：

   ```bash
   AIIA_WEBVIEW_BENCH_OUTPUT=/tmp/aiia-webview.ndjson cursor .
   npm run vscode:webview-bench -- --input /tmp/aiia-webview.ndjson
   ```

4. 只有长提示词慢时，给面板为当前任务发的请求计时：
   `curl -s -o /dev/null -w '%{time_total}\n' http://localhost:8080/api/config`。

## 16. Cursor 把服务器标成 "Needs Authentication"，或工具列表里多出一个 `mcp_auth`

**症状**：服务器显示 **Needs Authentication**，或工具列表里多出一个 `mcp_auth` 工具。

**原因**：本服务走 stdio（`ai-intervention-agent`）。只要有错误文本含 `unauthorized` 或 `401`，Cursor 就会加上 `mcp_auth`，并把服务器标成需要认证。例如，Web UI 端口上的另一个程序可能返回这样的错误。

**修复**：在 MCP 日志（或 `~/Library/Application Support/Cursor/logs/.../mcp-server-user-*.log`）里搜 `401` 和 `unauthorized`。搜到的话，见 §1。然后运行 **Developer: Reload Window**。Web UI 自己返回的 `403 Forbidden` 页面（Web UI 日志里写着 `refused access from <地址>`）是另一个问题，查 `network_security.allowed_networks` 和 `blocked_ips`。

## 17. 提示词里的本地图片被替换成说明，或显示为破图

**症状**：`![shot](path)` 变成说明或破图。

**原因**：MCP 服务会把它允许的图片内联。跳过某张图时，说明里写明原因，例如 `outside the allowed folders`、
`file not found`，或超出大小、数量上限。限制见 [`configuration.zh-CN.md`](configuration.zh-CN.md)。

没有说明的破图另有原因：

- 图片是远程 `https:` 地址，页面的内容安全策略（CSP）会拦截它。
- `local_image_dirs = []` 关闭了这个功能。
- Web UI 重启过。它只把图片放在内存里。

**修复**：

1. 把日志级别设为 `DEBUG`（见本页开头），再发一次提示词，在 MCP 日志里搜 `本地图片`。
   一条 `INFO` 行统计已附带和跳过的张数，每张被跳过的图有一条 `DEBUG` 行写明原因。
2. 看 Web UI 对任务第一张图返回的状态码：
   `curl -s -o /dev/null -w '%{http_code}\n' http://localhost:8080/api/tasks/<task_id>/images/0`
3. 客户端没有发送工作区目录时，设 `local_image_dirs = ["auto", "~/work"]`。

## 18. MCP 服务端每次启动都记录 `WARNING`：`event=server.boot`

**症状**：每次启动都以 `WARNING` 级别记录 `event=server.boot version=… transport=stdio …`。

**原因**：这是有意加的启动横幅。默认日志级别是 `WARNING`，所以这一行会显示。报 bug 时请附上它。要隐藏它，设 `web_ui.log_level = "ERROR"` 并重启 MCP 服务端。服务端只在启动时读取日志级别。

## 19. Web UI 里的按钮没反应，浏览器里看到 `403 cross_origin_write_blocked`

**症状**：写入失败，返回 `cross_origin_write_blocked`。在反向代理后面或自定义主机上，Web UI 日志里有 `refused a cross-origin write: <方法> <路径> (Origin=…, Host=…, Sec-Fetch-Site=…)`。

**原因**：改变状态的请求必须来自 Web UI 自己的来源，或来自允许的来源。纯 HTTP 的 nginx 如果改写 `Host`，这个匹配就会失败。完整规则见 [`configuration.zh-CN.md`](configuration.zh-CN.md)。

**修复**：

1. 把 `web_ui.external_base_url` 设为你在浏览器里输入的地址，并重启 MCP 服务端。
2. 在 nginx 里设 `proxy_set_header Host $http_host;`，并把主机名加到 `network_security.trusted_hosts`。

另见 [`deployment.zh-CN.md`](deployment.zh-CN.md)。

## 20. 调用在大约两分钟后以 `MCP error -32001: Request timed out` 结束

**症状**：调用约 120 秒（Cursor IDE）或约 60 秒（CLI agent）后失败。提问可能仍在页面上。

**原因**：客户端有空闲超时。如果客户端调用时带了 progress token，服务器每 20 秒发一次 progress（`Waiting for human feedback (N s)`）。1.9.0 之前的版本不发 progress。CLI agent 忽略 progress，固定 60 秒就结束。它也忽略 `mcp.json` 里服务条目的 `timeout` 字段（用 Cursor SDK 1.5.2 的 agent 运行时和 `timeout: 600` 验证过：调用仍在 60 秒后结束）。后端等待的下限和 `frontend_countdown` 见 [`configuration.zh-CN.md`](configuration.zh-CN.md#feedback反馈超时)。

**修复**：尽快回答；面板打开时降低 `frontend_countdown`；客户端允许的话，调大客户端超时。日志行 `等待任务完成:` 显示服务端的上限（默认倒计时 240 秒时是 `超时: 280秒`）。如果调用在约 120 秒时失败，而服务端上限更大，就是客户端超时造成的。

## 21. 有提问在等回答时 Web UI 页面不响应了，MCP 日志写着 `Web UI 没有响应`

**症状**：浏览器显示 `ERR_CONNECTION_REFUSED`，随后恢复。日志里有类似这样的一行：
`Web UI 没有响应（连续 3 次连接被拒绝），任务 <task_id> 仍在等待，正在重新启动（第 1/3 次）`。

**原因**：任务在等待时，Web UI 退出了。多个窗口共用一个 `web_ui.port`、`kill` 或崩溃都会这样。服务端最多重启 Web UI 3 次，并从 `config.toml` 旁边的 `tasks-<端口>.json` 恢复任务。重启失败时，日志里有 `重新启动 Web UI 失败`，常见原因见 §1。

**修复**：一般等一会儿再刷新页面。页面不恢复的话，运行 `lsof -nP -iTCP:8080 -sTCP:LISTEN`（用你的 `web_ui.port`），看是哪个进程在监听这个端口。

## 22. 较长的消息显示为纯文本

**症状**：提问显示成等宽的原文块，Markdown 标记还留在里面。Web UI 页面和 VS Code 面板都会这样。

**原因**：两边都在浏览器里渲染 Markdown，而渲染某些很长的输入时会变得非常慢。消息超过 200,000 字符时，改成一个纯文本块显示。服务器原样发送文本，不参与这件事。

面板用 `marked` 渲染 Markdown，在另外两种情况下也显示纯文本。一是 `marked` 还没加载好：面板启动时就加载它，最多等 5 秒，加载好后把消息重新画成 Markdown。二是 `marked` 抛出了错误。

**修复**：发短一点的消息，或拆成两条。纯文本是完整的，可以读到全部内容。在 VS Code 里把 `ai-intervention-agent.logLevel` 设为 `debug`，每次发生时输出面板里有一行 `message has N characters, rendering as plain text`（N 是长度，不写正文）。

## 23. 日志写着 `加载配置文件失败`，程序在用默认配置运行

**症状**：日志里有一行 `ERROR`：`加载配置文件失败: <路径>: <原因>`，后面跟着一行 `WARNING`：`先用默认配置运行，不会改写这个配置文件`。你改的设置没有生效。启动时还有第二行 `ERROR`：`读取 network_security 配置失败`，说明程序只监听 `127.0.0.1`、只放行本机访问。

**原因**：文件的内容有错：TOML 语法错误（原因里有行号和列号）、同一个键写了两次，或文本不是 UTF-8。程序不会改写这样的文件，你写的内容原样保留。

**修复**：打开日志里写出的那个文件，改掉原因里指出的那一行，保存。运行中的进程几秒内会重新加载。监听地址要重启 MCP 服务端后才会变。想从默认值重新开始，就删掉这个文件，程序下次启动时会写一份新的。

## 24. Web UI 显示登录页，或者回 `401`

**症状**：手机或另一台电脑看到一个要 token 的页面。脚本收到 `401`，错误码是 `token_required`、`invalid_token` 或 `token_not_configured`；错了 10 次 token 之后收到带 `Retry-After` 的 `429`。运行 Web UI 的那台电脑上的浏览器仍然正常，用 `http://ai.local:8080` 或那台电脑的局域网地址打开也一样（Web UI 监听 `0.0.0.0` 时）。`serverUrl` 是局域网地址时，VS Code 面板一直是空的。`interactive_feedback` 连续失败三次后停下，原因以 `Web UI 拒绝了新任务（HTTP 401` 开头。每个错误的 token 在 Web UI 日志里有一行 `refused <地址>: the API token is not right (<方法> <路径>)`（登录页上输错时是 `refused the sign-in of <地址>: the API token is not right`）；没有设置 token 时，启动日志里还有 `the Web UI listens on 0.0.0.0, which is more than this computer, but network_security.api_token is not set`。

**原因**：Web UI 监听的地址不只是本机（`network_security.bind_interface` 是 `0.0.0.0` 或局域网地址）。不在本机的客户端要出示 `network_security.api_token`。这就是[令牌墙](configuration.zh-CN.md#令牌墙)。

**修复**：

1. `token_not_configured`：没有设置 token。监听 `0.0.0.0` 的 Web UI，在它所在的电脑上运行 `curl -X POST http://127.0.0.1:8080/api/system/rotate-api-token`（用你的 `web_ui.port`）。只监听一个局域网地址的 Web UI 在那里不应答，请改为在 `config.toml` 的 `[network_security]` 下写入 `api_token`（至少 16 个字符）。Web UI 和本机的 MCP 服务约 2 秒内生效。
2. `token_required` 或 `invalid_token`：在登录页贴上 `api_token` 的值，或者打开一次 `http://<地址>:8080/#token=<token>`。脚本发 `Authorization: Bearer <token>` 或 `X-API-Token: <token>`。
3. `429`：等 `Retry-After` 给出的秒数。等待按地址计算，在这 10 次错误里最早的一次满 60 秒后结束。
4. 浏览器一再要求登录：检查它是否为这个地址保存 cookie。换了 `api_token`，所有浏览器都要重新登录，已经打开的页面也一样。它会在约 30 秒内自己刷新到登录页；页面里有你输入的文字或图片时，它提示登录已失效并保留它们：先复制要留的内容，再刷新页面，重新登录。
5. VS Code 面板：它发不了 token。把 `ai-intervention-agent.serverUrl` 设成本机的地址，例如 `http://localhost:8080`。别的电脑上的 Web UI 用 SSH 隧道（`ssh -L 8080:127.0.0.1:8080 <host>`）。
6. iPhone 上的快捷指令网页视图：它可能不保存 cookie。把 token 放进快捷指令的地址：`http://ai.local:8080/#token=<token>`。
7. 看到的是普通的 `403 Forbidden` 页面，不是登录页：`network_security.allowed_networks` 和 `blocked_ips` 的检查在令牌墙之前，客户端的地址没通过。默认的名单是本机加 `192.168.0.0/16`、`10.0.0.0/8`、`172.16.0.0/12`。经 VPN 连来、地址在别的网段的手机（Tailscale 用 `100.64.0.0/10`），或者用 IPv6 连来的手机，要把它的网段加进名单。两个名单拦下的请求，Web UI 日志里都是 `refused access from <地址>`。

## 25. 代码块没有颜色

**症状**：在 Web UI 页面或 VS Code 面板里，围栏代码块显示成无颜色的等宽纯文本。

**原因**：Prism 在浏览器和 VS Code 的 webview 里给代码上色。有两种原因。

- 代码块超过 12,000 个字符。Prism 的语法规则处理某些输入时耗时按平方增长：连续 20,000 个字母会让 JavaScript 语法规则忙上两秒，100,000 个字符的 `<a ` 会让 HTML 语法规则忙上二十秒。页面和面板对超过 12,000 个字符的代码块不上色，所以一个代码块不会让标签页或面板卡住。文本是完整的，复制按钮会复制全部内容。
- 语言不在名单里。页面和面板给围栏标成 `js`、`css`、`html`、`bash`（`sh`、`zsh`）、`c`、`cpp`、`csharp`（`cs`）、`diff`（`patch`）、`docker`（`dockerfile`）、`go`（`golang`）、`ini`、`java`、`json`（`jsonc`）、`jsx`、`kotlin`（`kt`）、`lua`、`makefile`（`make`）、`markdown`（`md`）、`nginx`、`php`、`powershell`（`pwsh`、`ps1`）、`python`（`py`）、`ruby`（`rb`）、`rust`（`rs`）、`scss`、`shell-session`（`console`）、`sql`、`swift`、`toml`、`tsx`、`typescript`（`ts`）或 `yaml`（`yml`）的代码块上色。第一次有代码块需要某种语言时，它们才加载这种语言的文件。其他语言（例如 `haskell`）的代码块保持纯文本。

**修复**：把长代码块拆成不足 12,000 个字符的几段，或直接读纯文本。名单里的语言没有颜色时，打开浏览器控制台，找 `/static/js/prism-components/` 的失败请求。在面板里，运行 `Developer: Open Webview Developer Tools`，找 `prism-components/` 的失败请求。

## 26. `cargo xtask build-ui` 停在 “the wasm32 target is not installed”

**症状**：页面的构建立刻停下，报 `Error: the wasm32 target is not installed. Run `rustup target add wasm32-unknown-unknown``。`rustup target list --installed` 里有 `wasm32-unknown-unknown`，运行 `rustup target add wasm32-unknown-unknown` 也没有任何变化。

**原因**：构建运行的 `rustc` 不是 rustup 固定的那个工具链的。`PATH` 里有别的 Rust 排在前面，例如 Homebrew 的 `rust` 包。那个 Rust 不读 `rust-toolchain.toml`，也没有 `wasm32` 目标。`~/.cargo/bin` 里的 rustup 代理指向一个已经不存在的文件（例如缺失的 `rustup-init`）时也一样：shell 会跳过运行不了的代理，改用 `PATH` 里的下一个 `rustc`。

**修复**：在克隆目录里运行 `rustc --print sysroot`。打印 `~/.rustup/toolchains/1.100.1-…` 下的目录才对；打印别的目录（例如 `/opt/homebrew/Cellar/rust/1.100.1`）就是原因。把固定的工具链放到这个 shell 的 `PATH` 最前面，再构建一次：

```bash
export PATH="$(dirname "$(rustup which rustc)"):$PATH"
export DYLD_FALLBACK_LIBRARY_PATH="$(rustc --print sysroot)/lib"   # 只在 macOS 上需要，见下
rustc --print sysroot   # 现在是 ~/.rustup/toolchains/ 下的目录
cargo xtask build-ui
cargo install --locked --path crates/ai-intervention-agent
```

第二个 `export` 只在 macOS 上需要。rustup 的代理会给它启动的程序设置 `DYLD_FALLBACK_LIBRARY_PATH`，而把工具链的目录放到 `PATH` 最前面，就绕过了代理。没有这个变量时，工具链里的 `rust-objcopy` 加载不到 `libLLVM.dylib`（[rust-lang/rust#164063](https://github.com/rust-lang/rust/issues/164063)）。构建仍然成功，但会为二进制打印一次 `warning: stripping debug info with `rust-objcopy` failed: signal: 6 (SIGABRT)`（说明里写着 `Library not loaded: @rpath/libLLVM.dylib`），而且发布版二进制保留着符号，所以大 3.1 MB。程序照常工作。构建脚本和过程宏不经过 `rust-objcopy`：`Cargo.toml` 在 `[profile.dev.build-override]` 和 `[profile.release.build-override]` 里设了 `strip = "none"`，所以 `cargo test`、`make ci` 和调试构建不论有没有这个变量都不会打印这条警告。cargo 会把一次构建的警告存下来，之后每次构建都再打印一遍，直到那个单元重新构建。以前在这个克隆里构建过、现在还看到它的话，先运行 `cargo clean -p ai-intervention-agent`，因为变量的新值不会让 cargo 重新构建。

要长期有效，就修好代理（`ls -l ~/.cargo/bin/rustc` 必须指向一个存在的文件），或者把另一个 `rust` 包从 `PATH` 的最前面拿掉。代理坏掉时，`rustup run 1.100.1 cargo xtask build-ui` 没有用：构建按名字启动 `rustc`（设了 `RUSTC` 变量时，启动它指向的程序），而 `rustup run` 放到 `PATH` 最前面的是 `~/.cargo/bin`，不是工具链的目录。

## 还是没解决？

1. [`SUPPORT.zh-CN.md`](../.github/SUPPORT.zh-CN.md)
2. 安全相关：[`SECURITY.zh-CN.md`](../.github/SECURITY.zh-CN.md)（勿开公开 issue）
3. [GitHub Discussion][disc]

[disc]: https://github.com/xiadengma/ai-intervention-agent/discussions
